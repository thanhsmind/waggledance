use crate::cli::{
    Cli, Command, GoalAction, IntakeAction, OutputArgs, ResultAction, RunsAction, TaskVerb,
    UpkeepAction,
};
use anyhow::{anyhow, Context, Result};
use clap::{CommandFactory, ValueEnum};
use serde_json::{json, Map, Value};
use std::io::{IsTerminal, Read};
use waggledance_core::config::registry_db_path;
use waggledance_core::intake::IntakeVerdict;
use waggledance_core::{Config, Engine, SqliteStore};

const VERBS: [&str; 15] = [
    "projects",
    "state",
    "facts",
    "dispatch",
    "await",
    "runs",
    "task",
    "result",
    "report",
    "goal",
    "nightly-review",
    "intake",
    "upkeep",
    "schema",
    "search",
];
const DELTA_TAIL_LINES: usize = 20;
const RECENT_DECISIONS_KEPT: usize = 3;
const SEARCH_MATCHES: usize = 3;
const STOPWORDS: [&str; 10] = [
    "the", "and", "for", "with", "from", "into", "that", "this", "are", "you",
];

enum Shape {
    Plain,
    Projects,
    StateRollup,
    StateOne,
    Runs,
    Await,
}

struct Call {
    tool: &'static str,
    args: Value,
    shape: Shape,
    out: OutputArgs,
}

pub fn run(command: Command) -> Result<()> {
    let value = match &command {
        Command::Schema { verb } => schema(verb.as_deref())?,
        Command::Search { text } => search(&text.join(" ")),
        Command::Intake { action } => intake(action)?,
        Command::Upkeep { action } => upkeep(action)?,
        Command::Runs {
            project,
            action:
                Some(RunsAction::Reconcile {
                    apply,
                    project: own,
                }),
            ..
        } => crate::reconcile::run_cli(
            own.as_ref().or(project.as_ref()).map(String::as_str),
            *apply,
        )?,
        other => {
            let call = build(other)?;
            let response = crate::mcp::call_tool(call.tool, call.args.clone())?;
            shape(&call, response)?
        }
    };
    print_json(&value)
}

fn upkeep(action: &UpkeepAction) -> Result<Value> {
    let engine = Engine::new(SqliteStore::open(&registry_db_path())?, Config::load());
    match action {
        UpkeepAction::Run => Ok(serde_json::to_value(crate::upkeep::run_pass(&engine)?)?),
        UpkeepAction::Daily { dry_run } => {
            let schedule =
                crate::upkeep::manual_schedule(&engine.config).map_err(|why| anyhow!(why))?;
            let now = time::OffsetDateTime::now_utc();
            Ok(serde_json::to_value(crate::upkeep::run_daily_pass(
                &engine, now, &schedule, *dry_run,
            )?)?)
        }
        UpkeepAction::Sweep {
            dry_run,
            since_hours,
            projects,
            day,
            report,
        } => crate::worktree_sweep::run(
            &engine,
            &crate::worktree_sweep::SweepOptions {
                dry_run: *dry_run,
                since_hours: *since_hours,
                projects: projects.clone(),
                day: day.clone(),
                report: *report,
            },
        ),
    }
}

fn intake(action: &IntakeAction) -> Result<Value> {
    let engine = Engine::new(SqliteStore::open(&registry_db_path())?, Config::load());
    match action {
        IntakeAction::Run => Ok(serde_json::to_value(crate::intake::run_pass(&engine)?)?),
        IntakeAction::List { verdict } => {
            let name = verdict
                .to_possible_value()
                .map(|v| v.get_name().to_string())
                .unwrap_or_default();
            crate::intake::list(&engine, IntakeVerdict::parse(&name)?)
        }
    }
}

fn print_json(value: &Value) -> Result<()> {
    let text = if std::io::stdout().is_terminal() {
        serde_json::to_string_pretty(value)?
    } else {
        serde_json::to_string(value)?
    };
    println!("{text}");
    Ok(())
}

fn read_task(task: &Option<String>, task_file: &Option<std::path::PathBuf>) -> Result<String> {
    if let Some(task) = task {
        return Ok(task.clone());
    }
    if let Some(path) = task_file {
        return std::fs::read_to_string(path)
            .with_context(|| format!("could not read --task-file {}", path.display()));
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .context("could not read the task from stdin")?;
    Ok(text)
}

fn put(args: &mut Value, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        args[key] = value;
    }
}

fn task_verb_name(verb: TaskVerb) -> String {
    verb.to_possible_value()
        .map(|v| v.get_name().to_string())
        .unwrap_or_default()
}

fn build(command: &Command) -> Result<Call> {
    let call = match command {
        Command::Projects(out) => Call {
            tool: "waggledance_projects",
            args: json!({}),
            shape: Shape::Projects,
            out: out.clone(),
        },
        Command::State { project, out } => {
            let mut args = json!({});
            put(&mut args, "project", project.as_ref().map(|p| json!(p)));
            Call {
                tool: "waggledance_ask_state",
                args,
                shape: if project.is_some() {
                    Shape::StateOne
                } else {
                    Shape::StateRollup
                },
                out: out.clone(),
            }
        }
        Command::Facts {
            project,
            remote,
            out,
        } => Call {
            tool: "waggledance_facts",
            args: json!({ "project": project, "remote": remote }),
            shape: Shape::Plain,
            out: out.clone(),
        },
        Command::Dispatch {
            project,
            leader,
            preset,
            pane_id,
            task,
            task_file,
            request_id,
            depends_on,
            follow_up_of,
            handoff,
            no_handoff,
            steer,
            provider,
            mode,
            thinking,
        } => {
            let mut args = json!({ "project": project, "task": read_task(task, task_file)? });
            put(&mut args, "leader", leader.then(|| json!(true)));
            put(&mut args, "preset", preset.as_ref().map(|v| json!(v)));
            put(&mut args, "pane_id", pane_id.as_ref().map(|v| json!(v)));
            put(
                &mut args,
                "request_id",
                request_id.as_ref().map(|v| json!(v)),
            );
            put(
                &mut args,
                "depends_on",
                (!depends_on.is_empty()).then(|| json!(depends_on)),
            );
            put(
                &mut args,
                "follow_up_of",
                follow_up_of.as_ref().map(|v| json!(v)),
            );
            put(
                &mut args,
                "handoff",
                if *handoff {
                    Some(json!(true))
                } else if *no_handoff {
                    Some(json!(false))
                } else {
                    None
                },
            );
            put(&mut args, "steer", steer.then(|| json!(true)));
            put(&mut args, "provider", provider.as_ref().map(|v| json!(v)));
            put(&mut args, "mode", mode.as_ref().map(|v| json!(v)));
            put(&mut args, "thinking", thinking.as_ref().map(|v| json!(v)));
            Call {
                tool: "waggledance_dispatch",
                args,
                shape: Shape::Plain,
                out: OutputArgs::default(),
            }
        }
        Command::Await {
            run_id,
            timeout,
            out,
        } => {
            let mut args = json!({ "run_id": run_id });
            put(&mut args, "timeout_seconds", timeout.map(|t| json!(t)));
            Call {
                tool: "waggledance_await",
                args,
                shape: Shape::Await,
                out: out.clone(),
            }
        }
        Command::Runs {
            project,
            status,
            out,
            action,
        } => {
            let mut args = json!({});
            put(&mut args, "project", project.as_ref().map(|p| json!(p)));
            put(&mut args, "status", status.as_ref().map(|v| json!(v)));
            put(&mut args, "limit", out.limit.map(|n| json!(n)));
            let shape = match action {
                Some(RunsAction::Show { run_id }) => {
                    args["run_id"] = json!(run_id);
                    Shape::Plain
                }
                Some(RunsAction::Reconcile { .. }) => {
                    return Err(anyhow!("reconcile runs locally, not through the daemon"))
                }
                None => Shape::Runs,
            };
            Call {
                tool: "waggledance_runs",
                args,
                shape,
                out: out.clone(),
            }
        }
        Command::Task {
            corr,
            action,
            text,
            req_id,
            override_unverified,
            out,
        } => {
            let mut args = json!({ "corr": corr, "action": task_verb_name(*action) });
            put(&mut args, "text", text.as_ref().map(|v| json!(v)));
            put(&mut args, "req_id", req_id.as_ref().map(|v| json!(v)));
            put(
                &mut args,
                "override_unverified",
                override_unverified.then(|| json!(true)),
            );
            Call {
                tool: "waggledance_task",
                args,
                shape: Shape::Plain,
                out: out.clone(),
            }
        }
        Command::Result { action, out } => {
            let args = match action {
                ResultAction::Ingest {
                    run,
                    file,
                    fetch,
                    check,
                } => {
                    let mut args = json!({ "action": "ingest", "run_id": run });
                    put(
                        &mut args,
                        "file",
                        file.as_ref().map(|p| json!(p.display().to_string())),
                    );
                    put(&mut args, "fetch", fetch.then(|| json!(true)));
                    put(&mut args, "check", check.then(|| json!(true)));
                    args
                }
                ResultAction::Request {
                    run,
                    goal,
                    task,
                    event,
                    profile,
                    criteria,
                    expected_revision,
                    ci_required,
                    ci_checks,
                    depends_on,
                } => {
                    let mut args = json!({
                        "action": "request",
                        "run_id": run,
                        "goal_id": goal,
                        "task_id": task,
                        "event_id": event,
                        "profile": profile,
                        "criteria": criteria,
                    });
                    put(
                        &mut args,
                        "expected_revision",
                        expected_revision.as_ref().map(|r| json!(r)),
                    );
                    put(&mut args, "ci_required", ci_required.then(|| json!(true)));
                    put(
                        &mut args,
                        "ci_checks",
                        (!ci_checks.is_empty()).then(|| json!(ci_checks)),
                    );
                    put(
                        &mut args,
                        "depends_on",
                        (!depends_on.is_empty()).then(|| json!(depends_on)),
                    );
                    args
                }
                ResultAction::Show { run_id } => json!({ "action": "show", "run_id": run_id }),
            };
            Call {
                tool: "waggledance_result",
                args,
                shape: Shape::Plain,
                out: out.clone(),
            }
        }
        Command::Goal { action, out } => {
            let args = match action {
                GoalAction::Create {
                    id,
                    title,
                    tasks,
                    require_artifacts,
                } => json!({
                    "action": "create",
                    "goal_id": id,
                    "title": title,
                    "tasks": tasks,
                    "require_artifacts": require_artifacts,
                }),
                GoalAction::Attach {
                    id,
                    project,
                    task,
                    run,
                } => json!({
                    "action": "attach",
                    "goal_id": id,
                    "project": project,
                    "task": task,
                    "run_id": run,
                }),
                GoalAction::Artifact {
                    id,
                    kind,
                    subject,
                    reference,
                    project,
                } => {
                    let mut args = json!({
                        "action": "artifact",
                        "goal_id": id,
                        "kind": kind,
                        "subject": subject,
                        "ref": reference,
                    });
                    put(&mut args, "project", project.as_ref().map(|p| json!(p)));
                    args
                }
                GoalAction::Show { id } => json!({ "action": "show", "goal_id": id }),
            };
            Call {
                tool: "waggledance_goal",
                args,
                shape: Shape::Plain,
                out: out.clone(),
            }
        }
        Command::Report { days, out } => Call {
            tool: "waggledance_report",
            args: json!({ "days": days }),
            shape: Shape::Plain,
            out: out.clone(),
        },
        Command::NightlyReview {
            event_id,
            since,
            out,
        } => {
            let mut args = json!({ "event_id": event_id });
            put(&mut args, "since", since.as_ref().map(|s| json!(s)));
            Call {
                tool: "waggledance_nightly_review",
                args,
                shape: Shape::Plain,
                out: out.clone(),
            }
        }
        _ => return Err(anyhow!("not an agent verb")),
    };
    Ok(call)
}

fn shape(call: &Call, response: Value) -> Result<Value> {
    if let Some(message) = response.pointer("/error/message").and_then(Value::as_str) {
        return Err(anyhow!("{message}"));
    }
    let result = response.get("result").cloned().unwrap_or(Value::Null);
    let text = result
        .pointer("/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or("");
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(anyhow!("{text}"));
    }
    let structured = result
        .get("structuredContent")
        .cloned()
        .unwrap_or_else(|| json!({ "text": text }));
    let (value, rows_key) = if call.out.full {
        let key = match call.shape {
            Shape::Projects | Shape::StateRollup => Some("projects"),
            Shape::Runs => Some("runs"),
            Shape::StateOne => Some("project"),
            _ => None,
        };
        (structured, key)
    } else {
        match call.shape {
            Shape::Plain => (structured, None),
            Shape::Projects => (summarize_projects(structured), Some("projects")),
            Shape::StateRollup => (summarize_rollup(structured), Some("projects")),
            Shape::StateOne => (summarize_digest(structured), None),
            Shape::Runs => (summarize_runs(structured), Some("runs")),
            Shape::Await => (summarize_await(structured), None),
        }
    };
    Ok(narrow(value, rows_key, &call.out))
}

fn pick(row: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for key in keys {
        if let Some(v) = row.get(*key) {
            out.insert((*key).to_string(), v.clone());
        }
    }
    Value::Object(out)
}

fn map_rows(structured: Value, key: &str, f: impl Fn(&Value) -> Value) -> Value {
    let rows: Vec<Value> = structured
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().map(f).collect())
        .unwrap_or_default();
    json!({ key: rows })
}

fn summarize_projects(structured: Value) -> Value {
    map_rows(structured, "projects", |p| {
        pick(p, &["id", "name", "root_path"])
    })
}

fn summarize_rollup(structured: Value) -> Value {
    let tier = structured.get("workload_tier").cloned();
    let mut out = map_rows(structured, "projects", |p| {
        let mut row = pick(
            p,
            &[
                "project_id",
                "feature",
                "phase",
                "mode",
                "waiting_on_live",
                "cell_counts",
            ],
        );
        let leaders = p
            .get("leaders")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        row["leader_count"] = json!(leaders);
        lane_headline(&mut row, p);
        if let Some(lanes) = p.get("lanes").and_then(Value::as_array) {
            row["lane_count"] = json!(lanes.len());
            row["lanes"] = lanes
                .iter()
                .map(|l| pick(l, &["feature", "phase", "activity"]))
                .collect();
        }
        for key in ["unfinished_lanes", "lanes_error"] {
            if let Some(v) = p.get(key) {
                row[key] = v.clone();
            }
        }
        for key in ["worktrees", "worktrees_error"] {
            if let Some(v) = p.get(key) {
                row[key] = v.clone();
            }
        }
        row
    });
    if let Some(tier) = tier {
        out["workload_tier"] = tier;
    }
    out
}

fn lane_headline(row: &mut Value, digest: &Value) {
    if digest.get("lanes").is_none() {
        return;
    }
    let (feature, phase, mode) = crate::mcp::headline(digest);
    row["feature"] = feature;
    row["phase"] = phase;
    row["mode"] = mode;
}

fn summarize_digest(structured: Value) -> Value {
    let mut digest = structured.get("project").cloned().unwrap_or(structured);
    let source = digest.clone();
    lane_headline(&mut digest, &source);
    if let Some(map) = digest.as_object_mut() {
        map.remove("sessions");
        if let Some(Value::Array(rows)) = map.get_mut("worktrees") {
            let keys = ["branch", "verdict", "ahead", "reason", "leaders"];
            *rows = rows.iter().map(|r| pick(r, &keys)).collect();
        }
        if let Some(decisions) = map
            .get_mut("recent_decisions")
            .and_then(Value::as_array_mut)
        {
            decisions.truncate(RECENT_DECISIONS_KEPT);
        }
    }
    digest
}

fn summarize_runs(structured: Value) -> Value {
    map_rows(structured, "runs", |r| {
        pick(
            r,
            &[
                "id",
                "project_id",
                "status",
                "run_state",
                "verification",
                "acceptance",
                "task_summary",
                "updated_at",
            ],
        )
    })
}

fn summarize_await(structured: Value) -> Value {
    let mut out = pick(&structured, &["run_id", "status"]);
    if let Some(delta) = structured.get("delta").and_then(Value::as_str) {
        let lines: Vec<&str> = delta.lines().collect();
        let start = lines.len().saturating_sub(DELTA_TAIL_LINES);
        out["delta"] = json!(lines[start..].join("\n"));
    }
    out
}

fn keep_fields(row: &mut Value, fields: &[String]) {
    if fields.is_empty() {
        return;
    }
    if let Some(map) = row.as_object_mut() {
        map.retain(|k, _| fields.iter().any(|f| f == k));
    }
}

fn narrow(mut value: Value, rows_key: Option<&str>, out: &OutputArgs) -> Value {
    match rows_key.and_then(|k| value.get_mut(k)) {
        Some(Value::Array(rows)) => {
            if let Some(limit) = out.limit {
                rows.truncate(limit);
            }
            rows.iter_mut().for_each(|r| keep_fields(r, &out.fields));
        }
        Some(row) => keep_fields(row, &out.fields),
        None => keep_fields(&mut value, &out.fields),
    }
    value
}

fn verb_commands() -> Vec<clap::Command> {
    let mut root = Cli::command();
    root.build();
    VERBS
        .iter()
        .filter_map(|name| root.find_subcommand(name).cloned())
        .collect()
}

fn help_of(cmd: &clap::Command) -> String {
    cmd.get_about().map(|a| a.to_string()).unwrap_or_default()
}

fn flags_of(cmd: &clap::Command) -> Vec<Value> {
    cmd.get_arguments()
        .filter(|a| a.get_id() != "help" && a.get_id() != "version")
        .map(|a| {
            let name = match a.get_long() {
                Some(long) => format!("--{long}"),
                None => a.get_id().to_string(),
            };
            json!({
                "name": name,
                "positional": a.is_positional(),
                "required": a.is_required_set(),
                "takes_value": a.get_action().takes_values(),
                "help": a.get_help().map(|h| h.to_string()).unwrap_or_default()
            })
        })
        .collect()
}

fn describe(cmd: &clap::Command) -> Value {
    let subcommands: Vec<Value> = cmd
        .get_subcommands()
        .filter(|s| s.get_name() != "help")
        .map(describe)
        .collect();
    json!({
        "name": cmd.get_name(),
        "help": help_of(cmd),
        "flags": flags_of(cmd),
        "subcommands": subcommands
    })
}

fn schema(verb: Option<&str>) -> Result<Value> {
    let commands = verb_commands();
    match verb {
        None => Ok(json!({ "verbs": commands.iter().map(describe).collect::<Vec<_>>() })),
        Some(name) => commands
            .iter()
            .find(|c| c.get_name() == name)
            .map(describe)
            .ok_or_else(|| anyhow!("no such verb: {name}; known verbs: {}", VERBS.join(", "))),
    }
}

fn terms_of(text: &str) -> Vec<String> {
    let mut terms: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3 && !STOPWORDS.contains(t))
        .map(str::to_string)
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

fn score(cmd: &clap::Command, terms: &[String]) -> usize {
    let name = cmd.get_name().to_lowercase();
    let help = help_of(cmd).to_lowercase();
    let mut flag_texts: Vec<String> = flags_of(cmd)
        .iter()
        .map(|f| {
            format!(
                "{} {}",
                f["name"].as_str().unwrap_or(""),
                f["help"].as_str().unwrap_or("")
            )
            .to_lowercase()
        })
        .collect();
    for sub in cmd.get_subcommands().filter(|s| s.get_name() != "help") {
        flag_texts.push(format!("{} {}", sub.get_name(), help_of(sub)).to_lowercase());
        flag_texts.extend(flags_of(sub).iter().map(|f| {
            format!(
                "{} {}",
                f["name"].as_str().unwrap_or(""),
                f["help"].as_str().unwrap_or("")
            )
            .to_lowercase()
        }));
    }
    terms
        .iter()
        .map(|term| {
            let mut s = 0;
            if name.contains(term.as_str()) {
                s += 3;
            }
            if help.contains(term.as_str()) {
                s += 2;
            }
            s + flag_texts
                .iter()
                .filter(|t| t.contains(term.as_str()))
                .count()
        })
        .sum()
}

fn usage_of(cmd: &clap::Command) -> String {
    let mut cmd = cmd.clone();
    let usage = cmd.render_usage().to_string();
    usage.trim_start_matches("Usage: ").trim().to_string()
}

fn search(text: &str) -> Value {
    let terms = terms_of(text);
    let mut scored: Vec<(usize, clap::Command)> = verb_commands()
        .into_iter()
        .map(|c| (score(&c, &terms), c))
        .filter(|(s, _)| *s > 0)
        .collect();
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    let matches: Vec<Value> = scored
        .iter()
        .take(SEARCH_MATCHES)
        .map(|(s, c)| {
            json!({
                "verb": c.get_name(),
                "score": s,
                "help": help_of(c),
                "usage": usage_of(c)
            })
        })
        .collect();
    json!({ "matches": matches })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use waggledance_core::domain::Run;
    use waggledance_core::{Config, Engine, SqliteStore};

    fn engine_with_runs(runs: usize) -> (Engine, Vec<tempfile::TempDir>) {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let mut dirs = Vec::new();
        for name in ["alpha", "beta"] {
            let dir = tempfile::Builder::new().prefix(name).tempdir().unwrap();
            engine.register(dir.path(), Some(name)).unwrap();
            dirs.push(dir);
        }
        let project = engine.list_projects().unwrap().remove(0);
        let now = waggledance_core::engine::now_rfc3339();
        for i in 0..runs {
            let run = Run {
                id: format!("run-{i}"),
                project_id: project.id.clone(),
                pane_id: "w1:p1".to_string(),
                preset_label: None,
                task: format!("first line {i}\nsecond line"),
                baseline: String::new(),
                marker: "HERDR_DONE_x".to_string(),
                status: "working".to_string(),
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            engine.insert_run(&run, None).unwrap();
        }
        (engine, dirs)
    }

    fn parse(args: &[&str]) -> Command {
        let mut argv = vec!["waggledance"];
        argv.extend_from_slice(args);
        Cli::try_parse_from(argv).unwrap().command
    }

    fn exec(engine: &Engine, args: &[&str]) -> Result<Value> {
        let call = build(&parse(args))?;
        let response = crate::mcp::call_tool_on(engine, call.tool, call.args.clone());
        shape(&call, response)
    }

    fn structured(engine: &Engine, tool: &str, args: Value) -> Value {
        crate::mcp::call_tool_on(engine, tool, args)["result"]["structuredContent"].clone()
    }

    #[test]
    fn state_summary_is_one_row_per_project_without_sessions() {
        let (engine, _dirs) = engine_with_runs(0);
        let out = exec(&engine, &["state"]).unwrap();
        let rows = out["projects"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(row.get("sessions").is_none() && row.get("recent_decisions").is_none());
            for key in [
                "project_id",
                "cell_counts",
                "leader_count",
                "waiting_on_live",
            ] {
                assert!(row.get(key).is_some(), "{key} missing in {row}");
            }
        }
    }

    #[test]
    fn state_full_equals_the_mcp_structured_content() {
        let (engine, _dirs) = engine_with_runs(0);
        let full = exec(&engine, &["state", "--full"]).unwrap();
        assert_eq!(
            full,
            structured(&engine, "waggledance_ask_state", json!({}))
        );
        let id = engine.list_projects().unwrap().remove(0).id;
        let one = exec(&engine, &["state", &id, "--full"]).unwrap();
        assert_eq!(
            one,
            structured(&engine, "waggledance_ask_state", json!({ "project": id }))
        );
    }

    #[test]
    fn one_project_state_drops_sessions_and_keeps_the_digest() {
        let (engine, _dirs) = engine_with_runs(0);
        let id = engine.list_projects().unwrap().remove(0).id;
        let out = exec(&engine, &["state", &id]).unwrap();
        assert!(out.get("sessions").is_none());
        assert_eq!(out["project_id"], json!(id));
    }

    #[test]
    fn runs_summary_has_task_summary_and_full_equals_mcp() {
        let (engine, _dirs) = engine_with_runs(2);
        let out = exec(&engine, &["runs"]).unwrap();
        let rows = out["runs"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(row["task_summary"]
                .as_str()
                .unwrap()
                .starts_with("first line"));
            assert!(row.get("task").is_none() && row.get("pane_id").is_none());
        }
        let full = exec(&engine, &["runs", "--full"]).unwrap();
        assert_eq!(full, structured(&engine, "waggledance_runs", json!({})));
    }

    #[test]
    fn runs_show_prints_the_full_task() {
        let (engine, _dirs) = engine_with_runs(1);
        let out = exec(&engine, &["runs", "show", "run-0"]).unwrap();
        assert_eq!(out["runs"][0]["task"], "first line 0\nsecond line");
    }

    #[test]
    fn fields_and_limit_narrow_rows() {
        let (engine, _dirs) = engine_with_runs(3);
        let out = exec(&engine, &["runs", "--limit", "2", "--fields", "id,status"]).unwrap();
        let rows = out["runs"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            let mut keys: Vec<&String> = row.as_object().unwrap().keys().collect();
            keys.sort();
            assert_eq!(keys, ["id", "status"]);
        }
    }

    #[test]
    fn runs_limit_above_the_default_returns_more_than_twenty() {
        let (engine, _dirs) = engine_with_runs(25);
        let default = exec(&engine, &["runs"]).unwrap();
        assert_eq!(default["runs"].as_array().unwrap().len(), 20);
        let out = exec(&engine, &["runs", "--limit", "30"]).unwrap();
        assert_eq!(out["runs"].as_array().unwrap().len(), 25);
    }

    #[test]
    fn runs_status_flag_forwards_the_filter() {
        let call = build(&parse(&["runs", "--status", "done", "--limit", "5"])).unwrap();
        assert_eq!(call.args, json!({ "status": "done", "limit": 5 }));

        let (engine, _dirs) = engine_with_runs(0);
        let project = engine.list_projects().unwrap().remove(0).id;
        let now = waggledance_core::engine::now_rfc3339();
        for (i, status) in ["done", "working", "done"].into_iter().enumerate() {
            let run = Run {
                id: format!("s-{i}"),
                project_id: project.clone(),
                pane_id: "w1:p1".to_string(),
                preset_label: None,
                task: "t".to_string(),
                baseline: String::new(),
                marker: "HERDR_DONE_x".to_string(),
                status: status.to_string(),
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            engine.insert_run(&run, None).unwrap();
        }
        let out = exec(&engine, &["runs", "--status", "done"]).unwrap();
        let rows = out["runs"].as_array().unwrap();
        assert_eq!(rows.len(), 2, "{out}");
        assert!(rows.iter().all(|r| r["status"] == "done"), "{out}");
    }

    #[test]
    fn tool_error_becomes_an_err_with_its_text() {
        let (engine, _dirs) = engine_with_runs(0);
        let err = exec(&engine, &["runs", "show", "nope"]).unwrap_err();
        assert!(err.to_string().contains("nope"), "{err}");
    }

    #[test]
    fn dispatch_maps_flags_to_tool_arguments() {
        let call = build(&parse(&[
            "dispatch",
            "--project",
            "p",
            "--leader",
            "--task",
            "do it",
            "--request-id",
            "r1",
            "--follow-up-of",
            "run-9",
            "--no-handoff",
            "--steer",
        ]))
        .unwrap();
        assert_eq!(call.tool, "waggledance_dispatch");
        assert_eq!(
            call.args,
            json!({
                "project": "p", "task": "do it", "leader": true, "request_id": "r1",
                "follow_up_of": "run-9", "handoff": false, "steer": true
            })
        );
    }

    #[test]
    fn dispatch_maps_repeated_depends_on_to_a_list() {
        let call = build(&parse(&[
            "dispatch",
            "--project",
            "p",
            "--leader",
            "--task",
            "go",
            "--depends-on",
            "run-1",
            "--depends-on",
            "req-2",
        ]))
        .unwrap();
        assert_eq!(call.args["depends_on"], json!(["run-1", "req-2"]));
        let none = build(&parse(&[
            "dispatch",
            "--project",
            "p",
            "--leader",
            "--task",
            "go",
        ]))
        .unwrap();
        assert!(none.args.get("depends_on").is_none());
    }

    #[test]
    fn dispatch_maps_runtime_flags_and_requires_leader() {
        let call = build(&parse(&[
            "dispatch",
            "--project",
            "p",
            "--leader",
            "--provider",
            "antigravity/gemini-4-hydrogen",
            "--mode",
            "full-access",
            "--thinking",
            "high",
            "--task",
            "do it",
        ]))
        .unwrap();
        assert_eq!(
            call.args,
            json!({
                "project": "p",
                "task": "do it",
                "leader": true,
                "provider": "antigravity/gemini-4-hydrogen",
                "mode": "full-access",
                "thinking": "high"
            })
        );
        assert!(crate::cli::Cli::try_parse_from([
            "waggledance",
            "dispatch",
            "--project",
            "p",
            "--provider",
            "codex",
            "--task",
            "do it",
        ])
        .is_err());
    }

    #[test]
    fn task_and_await_map_flags_to_tool_arguments() {
        let call = build(&parse(&["task", "c1", "reply", "--text", "go"])).unwrap();
        assert_eq!(
            call.args,
            json!({ "corr": "c1", "action": "reply", "text": "go" })
        );
        let call = build(&parse(&["await", "run-1", "--timeout", "5"])).unwrap();
        assert_eq!(
            call.args,
            json!({ "run_id": "run-1", "timeout_seconds": 5 })
        );
    }

    #[cfg(unix)]
    fn permit_rig() -> (Engine, tempfile::TempDir) {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("paseo");
        let log = dir.path().join("permit.log");
        let hang = dir.path().join("hang");
        std::fs::write(
            &bin,
            format!(
                "#!/bin/sh\ncase \"$1\" in\n  ls) echo '[]' ;;\n  permit)\n    echo \"$*\" >> '{}'\n    if [ -f '{}' ]; then exec sleep 60; fi\n    echo '{{}}' ;;\nesac\n",
                log.display(),
                hang.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut config = Config::default();
        config.paseo.enabled = Some(true);
        config.paseo.binary = bin.to_string_lossy().into_owned();
        config.terminal.notify_enabled = false;
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let project = engine.register(dir.path(), Some("permits")).unwrap();
        engine
            .insert_task("t-1", &project.id, "2026-12-18T00:00:00Z")
            .unwrap();
        engine
            .mark_task_delivered("t-1", "lead-1", "2026-12-18T00:01:00Z")
            .unwrap();
        (engine, dir)
    }

    #[cfg(unix)]
    fn ask(engine: &Engine, req_id: &str) {
        engine
            .insert_permission_request(&waggledance_core::domain::PermissionRequest {
                req_id: req_id.into(),
                corr: "t-1".into(),
                leader_id: "lead-1".into(),
                tool: "Bash".into(),
                description: "rm -rf build".into(),
                seen_at: "2026-12-18T00:02:00Z".into(),
                answered_at: None,
                closed_at: None,
            })
            .unwrap();
    }

    fn open_requests(engine: &Engine) -> Vec<String> {
        engine
            .unanswered_permission_requests("t-1")
            .unwrap()
            .into_iter()
            .map(|r| r.req_id)
            .collect()
    }

    #[test]
    #[cfg(unix)]
    fn task_allow_and_deny_from_the_cli_reach_paseo_and_answer_the_request() {
        let (engine, dir) = permit_rig();
        ask(&engine, "req-a");
        ask(&engine, "req-d");
        let allowed = exec(&engine, &["task", "t-1", "allow", "--req-id", "req-a"]).unwrap();
        assert_eq!(allowed["answer"], "allow", "{allowed}");
        assert_eq!(allowed["req_id"], "req-a");
        assert_eq!(open_requests(&engine), ["req-d"]);
        let denied = exec(&engine, &["task", "t-1", "deny"]).unwrap();
        assert_eq!(denied["answer"], "deny", "{denied}");
        assert_eq!(denied["req_id"], "req-d");
        assert!(open_requests(&engine).is_empty());
        let log = std::fs::read_to_string(dir.path().join("permit.log")).unwrap();
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            [
                "permit allow lead-1 req-a --json",
                "permit deny lead-1 req-d --json"
            ]
        );
    }

    #[test]
    #[cfg(unix)]
    fn a_cli_permit_that_times_out_exits_with_an_error_and_grants_nothing() {
        let (engine, dir) = permit_rig();
        ask(&engine, "req-1");
        std::fs::write(dir.path().join("hang"), "").unwrap();
        let err = exec(&engine, &["task", "t-1", "allow"]).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("permit allow lead-1 req-1 failed"), "{text}");
        assert!(text.contains("timed out"), "{text}");
        assert_eq!(open_requests(&engine), ["req-1"]);
        std::fs::remove_file(dir.path().join("hang")).unwrap();
        let denied = exec(&engine, &["task", "t-1", "deny"]).unwrap();
        assert_eq!(denied["answer"], "deny", "{denied}");
        assert!(open_requests(&engine).is_empty());
    }

    #[test]
    fn task_allow_and_deny_map_to_the_same_tool_with_the_request_id() {
        for verb in ["allow", "deny"] {
            let call = build(&parse(&["task", "c1", verb, "--req-id", "req-1"])).unwrap();
            assert_eq!(call.tool, "waggledance_task");
            assert_eq!(
                call.args,
                json!({ "corr": "c1", "action": verb, "req_id": "req-1" })
            );
            let bare = build(&parse(&["task", "c1", verb])).unwrap();
            assert_eq!(bare.args, json!({ "corr": "c1", "action": verb }));
        }
    }

    #[test]
    fn await_summary_keeps_status_and_the_delta_tail() {
        let structured = json!({
            "run_id": "r", "status": "done", "age_secs": 4,
            "delta": (0..40).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n")
        });
        let out = summarize_await(structured);
        assert_eq!(out["status"], "done");
        assert!(out.get("age_secs").is_none());
        let delta = out["delta"].as_str().unwrap();
        assert_eq!(delta.lines().count(), DELTA_TAIL_LINES);
        assert!(delta.ends_with("line 39"));
    }

    #[test]
    fn schema_covers_every_verb_with_flags() {
        let all = schema(None).unwrap();
        let names: Vec<&str> = all["verbs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, VERBS);
        let dispatch = schema(Some("dispatch")).unwrap();
        let flags: Vec<&str> = dispatch["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        for flag in [
            "--project",
            "--leader",
            "--preset",
            "--pane-id",
            "--task",
            "--task-file",
            "--request-id",
            "--follow-up-of",
            "--handoff",
            "--no-handoff",
            "--steer",
        ] {
            assert!(flags.contains(&flag), "{flag} missing from {flags:?}");
        }
        let runs = schema(Some("runs")).unwrap();
        assert_eq!(runs["subcommands"][0]["name"], "show");
        assert!(schema(Some("bogus")).is_err());
    }

    #[test]
    fn search_ranks_dispatch_first_for_dispatch_shaped_queries() {
        for query in [
            "dispatch",
            "dispatch a task to the leader",
            "send work to the project leader",
        ] {
            let out = search(query);
            assert_eq!(out["matches"][0]["verb"], "dispatch", "{query}: {out}");
            assert!(out["matches"][0]["usage"]
                .as_str()
                .unwrap()
                .starts_with("waggledance dispatch"));
        }
    }

    #[test]
    fn top_level_help_names_search() {
        let help = Cli::command().render_help().to_string();
        assert!(help.contains("waggledance search"), "{help}");
    }

    fn plain_canonical(path: &std::path::Path) -> std::path::PathBuf {
        let canonical = std::fs::canonicalize(path).unwrap();
        match canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            Some(plain) if cfg!(windows) => std::path::PathBuf::from(plain),
            _ => canonical,
        }
    }

    fn git_in(dir: &std::path::Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    #[test]
    fn several_lanes_give_a_count_and_a_list_and_no_single_feature() {
        let lane = |f: &str| json!({ "feature": f, "phase": "swarming", "activity": "working" });
        let project = |lanes: Vec<Value>, unfinished: u64| {
            let rollup = json!({ "projects": [{ "project_id": "p", "feature": "vimeo",
                "phase": "planning", "mode": "tiny", "lanes": lanes,
                "unfinished_lanes": unfinished }] });
            summarize_rollup(rollup)["projects"][0].clone()
        };
        let two = project(vec![lane("trash"), lane("web")], 3);
        assert_eq!(two["feature"], Value::Null);
        assert_eq!(two["lane_count"], 2);
        assert_eq!(two["lanes"][1]["feature"], "web");
        assert_eq!(project(vec![lane("trash")], 3)["feature"], "trash");
        assert_eq!(project(Vec::new(), 1)["feature"], "vimeo");
        assert_eq!(project(Vec::new(), 9)["feature"], Value::Null);
    }

    #[test]
    fn one_project_state_lists_worktree_rows_and_the_rollup_counts_them() {
        let dir = tempfile::tempdir().unwrap();
        let root = plain_canonical(dir.path()).join("main");
        std::fs::create_dir(&root).unwrap();
        git_in(&root, &["init", "-q", "-b", "main"]);
        git_in(&root, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let wt = root.parent().unwrap().join("feat");
        git_in(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt/feat",
                wt.to_str().unwrap(),
            ],
        );
        git_in(&wt, &["commit", "-q", "--allow-empty", "-m", "work"]);
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        engine.register(&root, Some("demo")).unwrap();
        let id = engine.list_projects().unwrap().remove(0).id;
        let one = exec(&engine, &["state", &id]).unwrap();
        assert_eq!(one["worktrees"][0]["verdict"], json!("unpromoted"));
        assert_eq!(one["worktrees"][0]["ahead"], json!(1));
        assert!(one["worktrees"][0].get("path").is_none());
        let full = exec(&engine, &["state", &id, "--full"]).unwrap();
        assert!(full["project"]["worktrees"][0].get("path").is_some());
        let rollup = exec(&engine, &["state"]).unwrap();
        assert_eq!(
            rollup["workload_tier"],
            json!({ "tier": "aggressive", "source": "default" })
        );
        assert_eq!(one["workload_tier"], json!("aggressive"));
        assert_eq!(
            rollup["projects"][0]["worktrees"],
            json!({ "unpromoted": 1, "orphaned": 0, "in_flight": 0 })
        );
    }

    #[test]
    fn cli_runs_summary_shows_a_done_run_without_a_verdict_as_done_no_verdict_pending() {
        let (engine, _dirs) = engine_with_runs(1);
        engine
            .update_run_status(
                "run-0",
                "done",
                &waggledance_core::engine::now_rfc3339(),
                None,
                None,
                "test",
                None,
            )
            .unwrap();
        let out = exec(&engine, &["runs"]).unwrap();
        let row = &out["runs"][0];
        assert_eq!(row["id"], "run-0");
        assert_eq!(row["run_state"], "done");
        assert_eq!(row["verification"], "no-verdict");
        assert_eq!(row["acceptance"], "pending");
    }

    #[test]
    fn cli_report_verb_maps_to_the_report_tool_with_a_default_of_seven_days() {
        let call = build(&parse(&["report"])).unwrap();
        assert_eq!(call.tool, "waggledance_report");
        assert_eq!(call.args["days"], 7);
        let call = build(&parse(&["report", "--days", "30"])).unwrap();
        assert_eq!(call.args["days"], 30);
    }

    #[test]
    fn report_runs_through_the_mcp_tool_and_prints_unknown_cost() {
        let (engine, _dirs) = engine_with_runs(1);
        let out = exec(&engine, &["report"]).unwrap();
        assert_eq!(out["total"]["runs"], 1);
        assert_eq!(out["total"]["cost"], "unknown");
        assert_eq!(out["total"]["cost_per_verified"], "undetermined");
    }

    #[test]
    fn cli_nightly_review_verb_maps_to_its_tool() {
        let call = build(&parse(&["nightly-review", "--event-id", "e1"])).unwrap();
        assert_eq!(call.tool, "waggledance_nightly_review");
        assert_eq!(call.args, json!({ "event_id": "e1" }));
        let call = build(&parse(&[
            "nightly-review",
            "--event-id",
            "e1",
            "--since",
            "2026-12-18T00:00:00Z",
        ]))
        .unwrap();
        assert_eq!(
            call.args,
            json!({ "event_id": "e1", "since": "2026-12-18T00:00:00Z" })
        );
    }

    #[test]
    fn cli_goal_verbs_map_to_the_goal_tool() {
        let call = build(&parse(&[
            "goal",
            "create",
            "--id",
            "g",
            "--title",
            "T",
            "--task",
            "a:1",
            "--task",
            "b:2",
            "--require-artifact",
            "raw_transcript",
            "--require-artifact",
            "summary",
        ]))
        .unwrap();
        assert_eq!(call.tool, "waggledance_goal");
        assert_eq!(
            call.args,
            json!({
                "action": "create", "goal_id": "g", "title": "T",
                "tasks": ["a:1", "b:2"],
                "require_artifacts": ["raw_transcript", "summary"]
            })
        );
        let call = build(&parse(&[
            "goal",
            "attach",
            "--id",
            "g",
            "--project",
            "a",
            "--task",
            "1",
            "--run",
            "r1",
        ]))
        .unwrap();
        assert_eq!(
            call.args,
            json!({ "action": "attach", "goal_id": "g", "project": "a", "task": "1", "run_id": "r1" })
        );
        let call = build(&parse(&[
            "goal",
            "artifact",
            "--id",
            "g",
            "--kind",
            "summary",
            "--subject",
            "m1",
            "--ref",
            "/s",
        ]))
        .unwrap();
        assert_eq!(
            call.args,
            json!({ "action": "artifact", "goal_id": "g", "kind": "summary", "subject": "m1", "ref": "/s" })
        );
        let call = build(&parse(&["goal", "show", "--id", "g"])).unwrap();
        assert_eq!(call.args, json!({ "action": "show", "goal_id": "g" }));
    }

    #[test]
    fn cli_result_verbs_map_to_the_result_tool() {
        let call = build(&parse(&["result", "ingest", "--run", "run-1", "--fetch"])).unwrap();
        assert_eq!(call.tool, "waggledance_result");
        assert_eq!(
            call.args,
            json!({ "action": "ingest", "run_id": "run-1", "fetch": true })
        );
        let call = build(&parse(&["result", "ingest", "--run", "run-1", "--check"])).unwrap();
        assert_eq!(
            call.args,
            json!({ "action": "ingest", "run_id": "run-1", "check": true })
        );
        let call = build(&parse(&[
            "result",
            "request",
            "--run",
            "run-1",
            "--goal",
            "g",
            "--task",
            "t",
            "--event",
            "ev",
            "--profile",
            "code",
            "--criterion",
            "C1",
            "--criterion",
            "C2",
            "--expected-revision",
            "abc123",
            "--ci-required",
            "--ci-check",
            "CI",
        ]))
        .unwrap();
        assert_eq!(
            call.args,
            json!({
                "action": "request", "run_id": "run-1", "goal_id": "g", "task_id": "t",
                "event_id": "ev", "profile": "code", "criteria": ["C1", "C2"],
                "expected_revision": "abc123", "ci_required": true, "ci_checks": ["CI"]
            })
        );
        let call = build(&parse(&["task", "c1", "accept", "--override-unverified"])).unwrap();
        assert_eq!(
            call.args,
            json!({ "corr": "c1", "action": "accept", "override_unverified": true })
        );
    }
}

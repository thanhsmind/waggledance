//! CLI surface (PRD §5.6). Registry commands operate on the shared SQLite DB;
//! the running daemon serves from the same DB. `serve`/`mcp` are the long-running
//! modes.

use crate::runtime;
use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};
use waggledance_core::bee_global_config::{self, GlobalConfig, KeyPath};
use waggledance_core::bee_upgrade::{self, Outcome, UpgradeOptions, UpgradeReport};
use waggledance_core::Config;

#[derive(Parser)]
#[command(
    name = "waggledance",
    version,
    about = "Supervisor for AI agent workflows",
    after_help = "Agent verbs: projects, state, dispatch, await, runs, task, intake, upkeep, schema, search.\nFind the verb for a job with `waggledance search <text>`; `waggledance schema` lists every verb and flag as JSON."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Start the supervisor daemon (background loops, no web server).
    Serve,
    /// Register a project.
    Register {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List registered projects.
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show daemon status.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Remove a project from the registry (files are not deleted).
    Unregister { project_id: String },
    /// Stop the running daemon.
    Stop,
    /// Restart the daemon: stop the running one (if any), then start a fresh
    /// detached daemon. Useful after changing config (config changes).
    Restart,
    /// Diagnose & auto-fix integration with Claude Code.
    Doctor {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        fix: bool,
    },
    /// Run the MCP server over stdio (used by Claude Code).
    Mcp,
    /// Install (or --remove) the pi extension or the OpenClaw bridge.
    Setup {
        #[arg(value_enum)]
        target: crate::setup::Target,
        #[arg(long)]
        remove: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Send one message to wd's inbox or a reply route (leaders use this to report back)."
    )]
    Mail {
        #[command(subcommand)]
        action: MailAction,
    },
    #[command(
        about = "Tell waggledance this leader is waiting on handed-out work, or release the wait."
    )]
    Hold {
        #[arg(long, required_unless_present = "release", conflicts_with = "release")]
        why: Option<String>,
        #[arg(long)]
        minutes: Option<u64>,
        #[arg(long)]
        release: bool,
    },
    /// Edit configuration.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    #[command(about = "Manage bee across registered projects.")]
    Bee {
        #[command(subcommand)]
        action: BeeAction,
    },
    /// Print the version (same value as `--version`).
    Version,
    #[command(about = "List registered projects as JSON.")]
    Projects(OutputArgs),
    #[command(about = "Show bee state: one summary row per project, or one project's digest.")]
    State {
        project: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Read a project's version, HEAD, tag, release and latest run results, each with its source and freshness; starts no leader and no run."
    )]
    Facts {
        project: String,
        #[arg(
            long,
            help = "Also ask the git remote and the published release, over the network"
        )]
        remote: bool,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Dispatch a task to a project's leader, a fresh agent preset or a running pane; returns a run_id. For work that needs that project's agent: answer progress, version or release questions with `facts`, `state` and `runs`."
    )]
    Dispatch {
        #[arg(long, help = "Registered project id")]
        project: String,
        #[arg(
            long,
            conflicts_with_all = ["preset", "pane_id"],
            help = "Hand the task to the project's Paseo leader"
        )]
        leader: bool,
        #[arg(long, help = "Spawn a fresh agent from this preset label")]
        preset: Option<String>,
        #[arg(long, help = "Send the task to this running pane id")]
        pane_id: Option<String>,
        #[arg(
            long,
            conflicts_with = "task_file",
            help = "The task text: its goal, limits and who set them, and which parts are only suggestions"
        )]
        task: Option<String>,
        #[arg(
            long,
            help = "Read the task text from this file; stdin when no task is given"
        )]
        task_file: Option<PathBuf>,
        #[arg(long, help = "Caller-chosen id so a retry never sends twice")]
        request_id: Option<String>,
        #[arg(
            long = "depends-on",
            requires = "leader",
            help = "Run id or request id of this project that must be done, and verified when a bee verdict is stored for it, before this leader run is sent (repeatable)"
        )]
        depends_on: Vec<String>,
        #[arg(
            long,
            help = "Run id or request id whose leader takes the task as a follow-up"
        )]
        follow_up_of: Option<String>,
        #[arg(
            long,
            conflicts_with = "no_handoff",
            help = "Start a fresh leader that takes over the follow-up's family"
        )]
        handoff: bool,
        #[arg(long, help = "Opt out of the automatic leader handoff")]
        no_handoff: bool,
        #[arg(
            long,
            help = "Send the task to the follow-up's leader as a context-only note"
        )]
        steer: bool,
        #[arg(
            long,
            requires = "leader",
            help = "Paseo provider or provider/model for the leader (e.g. antigravity/gemini-4-hydrogen)"
        )]
        provider: Option<String>,
        #[arg(
            long,
            requires = "leader",
            help = "Paseo mode for the leader (overrides .waggledance.toml and global [paseo])"
        )]
        mode: Option<String>,
        #[arg(
            long,
            requires = "leader",
            help = "Paseo thinking level for the leader (overrides .waggledance.toml and global [paseo])"
        )]
        thinking: Option<String>,
    },
    #[command(
        about = "Wait for a dispatched run to finish or block; prints its status and transcript tail."
    )]
    Await {
        run_id: String,
        #[arg(long, help = "Max seconds to wait, clamped to 60")]
        timeout: Option<u64>,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "List dispatched runs with a one-line task summary; `runs show` prints one run in full."
    )]
    Runs {
        #[arg(long, help = "Only this project's runs")]
        project: Option<String>,
        #[arg(long, help = "Only runs with exactly this status")]
        status: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
        #[command(subcommand)]
        action: Option<RunsAction>,
    },
    #[command(
        about = "Answer a leader's task by corr: reply, redo, accept, allow, deny or dismiss."
    )]
    Task {
        corr: String,
        #[arg(value_enum)]
        action: TaskVerb,
        #[arg(long, help = "The user's words, required for reply and redo")]
        text: Option<String>,
        #[arg(long, help = "Permission request id for allow and deny")]
        req_id: Option<String>,
        #[arg(
            long,
            help = "Accept even though the stored verdict is unverified or rejected; recorded in the acceptance note. A run with no verdict needs no override"
        )]
        override_unverified: bool,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Store a bee.result/v1 for a run and show its verdict: `result ingest` reads a file or fetches from bee, `result show` prints what is stored."
    )]
    Result {
        #[command(subcommand)]
        action: ResultAction,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Cross-project goals: `goal create` lists required tasks and artifact kinds, `goal attach` binds a task to its run, `goal artifact` records an artifact for a subject, `goal show` prints the verdict."
    )]
    Goal {
        #[command(subcommand)]
        action: GoalAction,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Print a verification report over the last N days, per project and in total: verified, unverified, rejected, no verdict, lost, timeout, stale, redo, human wait time and cost."
    )]
    Report {
        #[arg(long, default_value_t = 7, help = "Window in days")]
        days: i64,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        name = "nightly-review",
        about = "Run the nightly review for one trigger event: aggregate failed runs since the previous review, hand each project with failures a signal through its leader, and print the report. The same event id again prints the stored report and dispatches nothing. Creates no schedule."
    )]
    NightlyReview {
        #[arg(
            long,
            help = "Id of the trigger event; one report and one dispatch per project for each id"
        )]
        event_id: String,
        #[arg(
            long,
            help = "RFC 3339 start of the window; default the previous review, else 24 hours"
        )]
        since: Option<String>,
        #[command(flatten)]
        out: OutputArgs,
    },
    #[command(
        about = "Pull code work from anphabe: `intake run` makes one pass and prints the report; `intake list` prints ledger rows."
    )]
    Intake {
        #[command(subcommand)]
        action: IntakeAction,
    },
    #[command(
        about = "Run scheduled upkeep: `upkeep run` asks each project's bee what is due and hands it to the leader; `upkeep daily` re-runs upkeep for projects changed in the last day."
    )]
    Upkeep {
        #[command(subcommand)]
        action: UpkeepAction,
    },
    #[command(
        about = "Print the supervisor board: role, open requests and the asks waiting on a human."
    )]
    Board {
        #[arg(long)]
        json: bool,
        #[arg(
            long,
            help = "Directory to map to a registered project (default: current dir)"
        )]
        cwd: Option<PathBuf>,
        #[arg(long, help = "Paseo agent id (default: $PASEO_AGENT_ID)")]
        agent_id: Option<String>,
    },
    #[command(about = "Print every agent verb, or one verb, with its flags and help as JSON.")]
    Schema { verb: Option<String> },
    #[command(about = "Find the agent verb for a job: ranks verbs by the words you give.")]
    Search {
        #[arg(required = true)]
        text: Vec<String>,
    },
}

#[derive(Args, Clone, Default)]
pub struct OutputArgs {
    #[arg(
        long,
        global = true,
        help = "Print the tool's full structuredContent unchanged"
    )]
    pub full: bool,
    #[arg(
        long,
        global = true,
        value_delimiter = ',',
        help = "Keep only these comma-separated keys on each row"
    )]
    pub fields: Vec<String>,
    #[arg(long, global = true, help = "Cap the number of rows")]
    pub limit: Option<usize>,
}

#[derive(Subcommand)]
pub enum RunsAction {
    #[command(about = "Print one run in full, including its whole task.")]
    Show { run_id: String },
    #[command(
        about = "List open runs silent for 24 hours with a verdict each; --apply closes the ones whose agent is gone as lost."
    )]
    Reconcile {
        #[arg(
            long,
            help = "Close the runs judged lost; without it nothing is written"
        )]
        apply: bool,
        #[arg(long, help = "Only this project's runs")]
        project: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum GoalAction {
    #[command(
        about = "Create a goal; repeating the same id changes nothing and adds missing tasks and kinds."
    )]
    Create {
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long = "task", help = "Required task as project:task_id, repeatable")]
        tasks: Vec<String>,
        #[arg(long = "require-artifact", help = "Required artifact kind, repeatable")]
        require_artifacts: Vec<String>,
    },
    #[command(about = "Bind a goal's task to the run that did it.")]
    Attach {
        #[arg(long)]
        id: String,
        #[arg(long)]
        project: String,
        #[arg(long)]
        task: String,
        #[arg(long, help = "Run id or request id")]
        run: String,
    },
    #[command(about = "Record an artifact of a kind for a subject such as a meeting id.")]
    Artifact {
        #[arg(long)]
        id: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        subject: String,
        #[arg(long = "ref", help = "Where the artifact lives")]
        reference: String,
        #[arg(long, help = "Project that produced the artifact")]
        project: Option<String>,
    },
    #[command(about = "Print a goal's verdict, reasons, tasks and artifacts.")]
    Show {
        #[arg(long)]
        id: String,
    },
}

#[derive(Subcommand)]
pub enum ResultAction {
    #[command(about = "Parse, re-derive and store one bee verdict for a run; record-only.")]
    Ingest {
        #[arg(long, help = "Run id or request id")]
        run: String,
        #[arg(
            long,
            conflicts_with_all = ["fetch", "check"],
            help = "Read the bee-verdict/1 (or legacy bee.result/v1) JSON from this file"
        )]
        file: Option<PathBuf>,
        #[arg(
            long,
            conflicts_with = "check",
            help = "Ask the project's bee for its stored verdict by request id; stores nothing when that bee has no `verdict` command"
        )]
        fetch: bool,
        #[arg(
            long,
            help = "Have the project's bee re-check the run's stored request"
        )]
        check: bool,
    },
    #[command(
        about = "Author and store the bee-verify-request/1 for a run, then print it for `bee verdict check --request` on a bee that still has that command; a stored request is never replaced."
    )]
    Request {
        #[arg(long, help = "Run id or request id")]
        run: String,
        #[arg(long)]
        goal: String,
        #[arg(long)]
        task: String,
        #[arg(long)]
        event: String,
        #[arg(long)]
        profile: String,
        #[arg(
            long = "criterion",
            required = true,
            help = "Criterion id; repeat per criterion"
        )]
        criteria: Vec<String>,
        #[arg(long)]
        expected_revision: Option<String>,
        #[arg(long)]
        ci_required: bool,
        #[arg(
            long = "ci-check",
            help = "CI check name; repeat; defaults to CI and Windows"
        )]
        ci_checks: Vec<String>,
        #[arg(long = "depends-on")]
        depends_on: Vec<String>,
    },
    #[command(about = "Print a run's stored verification, reasons and result.")]
    Show { run_id: String },
}

#[derive(Subcommand)]
pub enum UpkeepAction {
    #[command(
        about = "Make one upkeep pass now, whatever [upkeep] says, and print what each project did."
    )]
    Run,
    #[command(
        about = "Make one daily upkeep pass now: projects with a git change in the last 24 hours get their knowledge and verify upkeep dispatched."
    )]
    Daily {
        #[arg(
            long,
            help = "Report the changed projects and kinds without dispatching or recording anything"
        )]
        dry_run: bool,
    },
    #[command(
        about = "Select the projects active in the last 48 hours and hand each leader the dry-run worktree-sweep skill, once per project per day; `--report` reads the recorded results."
    )]
    Sweep {
        #[arg(
            long,
            conflicts_with = "report",
            help = "Report the selected projects without dispatching or recording anything"
        )]
        dry_run: bool,
        #[arg(
            long,
            value_name = "HOURS",
            conflicts_with = "report",
            help = "Activity window in hours (default: [worktree_sweep] since_hours, 48)"
        )]
        since_hours: Option<u64>,
        #[arg(
            long = "project",
            value_name = "ID",
            help = "Narrow to this project id; repeatable"
        )]
        projects: Vec<String>,
        #[arg(
            long,
            value_name = "YYYY-MM-DD",
            help = "Day that scopes the request id (default: today in [upkeep] daily_utc_offset)"
        )]
        day: Option<String>,
        #[arg(
            long,
            help = "Print the recorded run status and the leader's json report for the day; dispatches nothing"
        )]
        report: bool,
    },
}

#[derive(Subcommand)]
pub enum IntakeAction {
    #[command(
        about = "Make one intake pass now and print what was dispatched, held, skipped and covered."
    )]
    Run,
    #[command(
        about = "Print intake ledger rows as JSON; held items unless --verdict says otherwise."
    )]
    List {
        #[arg(
            long,
            value_enum,
            default_value = "held",
            help = "Which verdict to list"
        )]
        verdict: IntakeVerdictArg,
    },
}

#[derive(ValueEnum, Clone, Copy)]
pub enum IntakeVerdictArg {
    Held,
    Dispatched,
    Skipped,
    Covered,
}

#[derive(ValueEnum, Clone, Copy)]
pub enum TaskVerb {
    Reply,
    Redo,
    Accept,
    Allow,
    Deny,
    Dismiss,
}

#[derive(Subcommand)]
pub enum MailAction {
    #[command(
        about = "Queue one message for wd or a reply route; the body is read from --body-file or stdin."
    )]
    Send {
        #[arg(long)]
        to: String,
        #[arg(long)]
        corr: String,
        #[arg(long)]
        kind: String,
        #[arg(long)]
        body_file: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum BeeAction {
    #[command(about = "Upgrade bee in every registered project; a dry run unless --apply.")]
    Upgrade {
        #[arg(long)]
        apply: bool,
        #[arg(long = "project")]
        project: Vec<String>,
        #[arg(
            long,
            help = "Also pass --skillstation to bee onboard: publish bee's skillstation skills into the hub"
        )]
        skillstation: bool,
        #[arg(
            long = "timeout",
            value_name = "SECS",
            help = "Seconds each bee onboard call may run (default 120, 900 with --skillstation)"
        )]
        timeout: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "View and edit bee's user-global config file.",
        long_about = "View and edit bee's user-global config file: $BEEHIVE_CONFIG_DIR/config.json, else $XDG_CONFIG_HOME/beehive/config.json, else ~/.config/beehive/config.json. Precedence, lowest to highest: built-in default < global file < project .bee/config.json < .bee/team.json < .bee/config.local.json. The keys guards, gate_bypass and hooks are per-project only and are refused."
    )]
    Config {
        #[command(subcommand)]
        action: BeeConfigAction,
    },
}

#[derive(Subcommand)]
pub enum BeeConfigAction {
    #[command(about = "Print the resolved global config path and whether it exists.")]
    Path,
    #[command(about = "Print the whole global config document.")]
    Show {
        #[arg(long)]
        json: bool,
    },
    #[command(about = "Print one value as JSON; exits non-zero when the key is absent.")]
    Get {
        key: String,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Set a dotted key; the value is parsed as JSON, else stored as a string.",
        long_about = "Set a dotted key (e.g. herding.agents) in the global file. The value is parsed as JSON; when it is not valid JSON it is stored as a JSON string. guards, gate_bypass and hooks are refused."
    )]
    Set { key: String, value: String },
    #[command(about = "Remove a dotted key from the global config.")]
    Unset { key: String },
    #[command(
        about = "Show, per project, which layer supplies a key and its value.",
        long_about = "Run each registered project's `.bee/bin/bee config explain --key <key> --json` and report the source (global|tracked|team|local|unset) and value per project. Precedence: built-in default < global file < project .bee/config.json < .bee/team.json < .bee/config.local.json."
    )]
    Explain {
        key: String,
        #[arg(long = "project")]
        project: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = "Remove a key from every project's bee config layers so the global value applies.",
        long_about = "Remove a dotted key from each registered project's .bee/config.json, .bee/config.local.json and .bee/team.json, and any parent object the removal empties, so the global value applies. A dry run unless --apply. Refuses when the global file does not set the key. A layer whose value differs from the global one is reported as differs and kept unless --force. Never commits; guards, gate_bypass and hooks are refused."
    )]
    Prune {
        key: String,
        #[arg(long = "project")]
        project: Vec<String>,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum ConfigAction {
    /// Open the config file (`~/.waggledance/config.toml`) in $EDITOR.
    Edit,
}

pub fn run(cli: Cli) -> Result<()> {
    // D2: arm the `~/.mdview` → `~/.waggledance` one-time migration for the
    // rest of this process. `run` is the single dispatch point every real
    // subcommand passes through (including `mcp` and `doctor`, which live
    // in their own modules), so arming it once here — before any of them
    // gets a chance to resolve the data directory — covers all of them
    // without a matching call at each one, and a re-exec of this same
    // binary (`runtime::spawn_daemon_detached`) re-arms itself the same way
    // by calling back into this function. No test in this workspace calls
    // `run`, so the migration stays disarmed for the entire test suite.
    waggledance_core::config::arm_data_dir_migration();
    match cli.command {
        Command::Serve => cmd_serve(),
        Command::Register { path, name, json } => cmd_register(&path, name.as_deref(), json),
        Command::List { json } => cmd_list(json),
        Command::Status { json } => cmd_status(json),
        Command::Unregister { project_id } => cmd_unregister(&project_id),
        Command::Stop => cmd_stop(),
        Command::Restart => cmd_restart(),
        Command::Doctor { json, dry_run, fix } => crate::doctor::run(json, dry_run, fix),
        Command::Mcp => crate::mcp::run(),
        Command::Board {
            json,
            cwd,
            agent_id,
        } => crate::board::run(json, cwd, agent_id),
        Command::Setup {
            target,
            remove,
            json,
        } => crate::setup::run(target, remove, json),
        Command::Mail { action } => crate::mail::run(action),
        Command::Hold {
            why,
            minutes,
            release,
        } => crate::hold::run(why, minutes, release),
        Command::Config { action } => match action {
            ConfigAction::Edit => cmd_config_edit(),
        },
        Command::Bee { action } => match action {
            BeeAction::Upgrade {
                apply,
                project,
                skillstation,
                timeout,
                json,
            } => cmd_bee_upgrade(apply, project, skillstation, timeout, json),
            BeeAction::Config { action } => cmd_bee_config(action),
        },
        Command::Version => {
            println!("waggledance {}", env!("CARGO_PKG_VERSION"));
            println!("source {}", env!("WAGGLEDANCE_SOURCE_FINGERPRINT"));
            Ok(())
        }
        agent => crate::agent_cli::run(agent),
    }
}

/// Resolved editor to spawn: the program name, its leading args (from
/// splitting a "program --flag"-shaped editor string), and the raw combined
/// string (unsplit, for error messages).
struct ResolvedEditor {
    display: String,
    program: String,
    args: Vec<String>,
}

/// Resolve which editor to spawn: prefer `visual` (`$VISUAL`), then `editor`
/// (`$EDITOR`), else a platform default (`notepad` on Windows, `vi`
/// elsewhere). Editors passed with args (e.g. "code --wait") are split on
/// whitespace; the config path is appended separately by the caller.
fn resolve_editor(visual: Option<String>, editor: Option<String>) -> ResolvedEditor {
    let editor = visual
        .or(editor)
        .unwrap_or_else(|| if cfg!(windows) { "notepad" } else { "vi" }.to_string());
    let mut parts = editor.split_whitespace();
    let program = parts.next().unwrap_or("vi").to_string();
    let args: Vec<String> = parts.map(str::to_string).collect();
    ResolvedEditor {
        display: editor,
        program,
        args,
    }
}

/// Classify the post-edit re-read of the config file into the message
/// `cmd_config_edit` prints: valid TOML (saved), invalid TOML (warning with
/// the parse error), or an unreadable file (re-read error).
fn classify_config_edit_outcome(path: &Path, read_result: std::io::Result<String>) -> String {
    match read_result {
        Ok(text) => match toml::from_str::<Config>(&text) {
            Ok(_) => format!(
                "Saved {}.\nRestart the daemon to apply: waggledance restart",
                path.display()
            ),
            Err(e) => format!(
                "Warning: {} is not valid TOML ({e}).\nwaggledance will ignore it and fall back to defaults until you fix it.",
                path.display()
            ),
        },
        Err(e) => format!("Could not re-read {}: {e}", path.display()),
    }
}

fn cmd_config_edit() -> Result<()> {
    let path = waggledance_core::config::config_path();
    // Materialize the file with current (or default) values so the editor opens
    // a fully-populated config, not an empty/absent file.
    Config::load()
        .save()
        .with_context(|| format!("writing {}", path.display()))?;

    let resolved = resolve_editor(std::env::var("VISUAL").ok(), std::env::var("EDITOR").ok());
    let status = std::process::Command::new(&resolved.program)
        .args(&resolved.args)
        .arg(&path)
        .status()
        .with_context(|| format!("launching editor '{}'", resolved.display))?;
    if !status.success() {
        println!("Editor exited without success; config left unchanged on disk.");
        return Ok(());
    }

    // Validate what the user saved: a broken TOML would otherwise be silently
    // ignored (Config::load falls back to defaults), so warn loudly instead.
    println!(
        "{}",
        classify_config_edit_outcome(&path, std::fs::read_to_string(&path))
    );
    Ok(())
}

fn cmd_bee_upgrade(
    apply: bool,
    only: Vec<String>,
    skillstation: bool,
    timeout: Option<u64>,
    json: bool,
) -> Result<()> {
    let engine = runtime::build_engine()?;
    let projects = engine.list_projects()?;
    let opts = UpgradeOptions {
        apply,
        only,
        skillstation,
        skillstation_workspace: bee_upgrade::skillstation_workspace(
            &engine.config.skillstation.workspace,
        ),
        timeout: timeout
            .map(std::time::Duration::from_secs)
            .unwrap_or_else(|| bee_upgrade::onboard_timeout(skillstation)),
    };
    let report = bee_upgrade::run(&projects, &opts).map_err(|e| anyhow::anyhow!("{e}"))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print!("{}", render_upgrade_text(&report));
    }
    let unfinished = report.unfinished();
    if !unfinished.is_empty() {
        anyhow::bail!(
            "bee upgrade did not finish in {} project(s): {}",
            unfinished.len(),
            unfinished.join(", ")
        );
    }
    Ok(())
}

fn cmd_bee_config(action: BeeConfigAction) -> Result<()> {
    let path = bee_global_config::config_path()?;
    match action {
        BeeConfigAction::Path => {
            let state = if path.exists() {
                "exists"
            } else {
                "does not exist"
            };
            println!("{} ({state})", path.display());
        }
        BeeConfigAction::Show { json } => {
            let cfg = GlobalConfig::load(&path)?;
            println!("{}", serde_json::to_string_pretty(cfg.document())?);
            if !cfg.exists() && !json {
                println!("note: {} does not exist", path.display());
            }
        }
        BeeConfigAction::Get { key, json: _ } => {
            let key = KeyPath::parse(&key)?;
            let cfg = GlobalConfig::load(&path)?;
            match cfg.get(&key) {
                Some(v) => println!("{}", serde_json::to_string_pretty(v)?),
                None => anyhow::bail!("{} is not set in {}", key.dotted(), path.display()),
            }
        }
        BeeConfigAction::Set { key, value } => {
            let key = KeyPath::parse(&key)?;
            let value = serde_json::from_str::<serde_json::Value>(&value)
                .unwrap_or(serde_json::Value::String(value));
            let mut cfg = GlobalConfig::load(&path)?;
            cfg.set(&key, value.clone())?;
            cfg.save()?;
            println!("{} = {}", key.dotted(), value);
        }
        BeeConfigAction::Unset { key } => {
            let key = KeyPath::parse(&key)?;
            let mut cfg = GlobalConfig::load(&path)?;
            if cfg.unset(&key) {
                cfg.save()?;
                println!("unset {}", key.dotted());
            } else {
                println!("{} was not set", key.dotted());
            }
        }
        BeeConfigAction::Explain { key, project, json } => {
            let key = KeyPath::parse(&key)?;
            let engine = runtime::build_engine()?;
            let rows = bee_global_config::explain(&engine.list_projects()?, &key, &project)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for r in &rows {
                    match &r.error {
                        Some(e) => println!("{}  error  {e}", r.id),
                        None => println!(
                            "{}  {}  {}",
                            r.id,
                            r.source.as_deref().unwrap_or("-"),
                            r.value.as_ref().map_or("-".to_string(), |v| v.to_string())
                        ),
                    }
                }
            }
        }
        BeeConfigAction::Prune {
            key,
            project,
            force,
            apply,
            json,
        } => {
            let key = KeyPath::parse(&key)?;
            let global = GlobalConfig::load(&path)?;
            let engine = runtime::build_engine()?;
            let rows = bee_global_config::prune(
                &engine.list_projects()?,
                &global,
                &key,
                &project,
                force,
                apply,
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                print!("{}", render_prune_text(&rows, apply));
            }
        }
    }
    Ok(())
}

fn render_prune_text(rows: &[bee_global_config::PruneRow], apply: bool) -> String {
    use bee_global_config::PruneAction;
    let mut out = String::new();
    if !apply {
        out.push_str("dry run: nothing written; pass --apply\n");
    }
    for r in rows {
        let detail = match (&r.detail, &r.file) {
            (Some(d), _) => d.clone(),
            (None, Some(f)) if r.applied => format!("wrote {}", f.display()),
            (None, Some(f)) => format!("would write {}", f.display()),
            (None, None) => "-".to_string(),
        };
        out.push_str(&format!(
            "{}  {}  {}  {detail}\n",
            r.id,
            r.layer.map_or("-", |l| l.label()),
            r.action.label()
        ));
    }
    let count = |a: PruneAction| rows.iter().filter(|r| r.action == a).count();
    out.push_str(&format!(
        "{} pruned, {} differs, {} absent, {} skipped, {} error\n",
        count(PruneAction::Pruned),
        count(PruneAction::Differs),
        count(PruneAction::Absent),
        count(PruneAction::Skipped),
        count(PruneAction::Error)
    ));
    out
}

fn status_word(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::UpToDate => "up_to_date",
        Outcome::Pending { .. } => "pending",
        Outcome::Upgraded { .. } => "upgraded",
        Outcome::AppliedNotCommitted { .. } => "applied_not_committed",
        Outcome::Skipped { .. } => "skipped",
        Outcome::Failed { .. } => "failed",
    }
}

fn render_upgrade_text(report: &UpgradeReport) -> String {
    let dash = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".to_string());
    let mut out = format!(
        "bee source: {} @ {} {}{}\ntarget: {}\n",
        report.source_root.display(),
        dash(&report.source_branch),
        dash(&report.source_head),
        if report.source_dirty { " (dirty)" } else { "" },
        dash(&report.target_version),
    );
    if let Some(w) = &report.skillstation_workspace {
        out.push_str(&format!("skillstation workspace: {}\n", w.path.display()));
    }
    for warning in &report.warnings {
        out.push_str(&format!("warning: {warning}\n"));
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for p in &report.projects {
        let word = status_word(&p.outcome);
        let (files, detail) = match &p.outcome {
            Outcome::UpToDate => (None, ""),
            Outcome::Pending { files } => (Some(files.len()), ""),
            Outcome::Upgraded { commit, files } => (Some(files.len()), commit.as_str()),
            Outcome::AppliedNotCommitted { files, error } => (Some(files.len()), error.as_str()),
            Outcome::Skipped { reason, files } => (Some(files.len()), reason.as_str()),
            Outcome::Failed { error, .. } => (None, error.as_str()),
        };
        out.push_str(&format!(
            "{}  {}  {}  {word}",
            p.id,
            dash(&p.branch),
            dash(&p.from_version)
        ));
        if let Some(n) = files {
            out.push_str(&format!("  {n} files"));
        }
        if !detail.is_empty() {
            out.push_str(&format!("  {detail}"));
        }
        if !p.notices.is_empty() {
            out.push_str(&format!("  {} notices", p.notices.len()));
        }
        out.push('\n');
        if let Outcome::Failed { writes, files, .. } = &p.outcome {
            for w in writes {
                out.push_str(&format!("  could not write {}: {}\n", w.path, w.error));
            }
            if !files.is_empty() {
                out.push_str(&format!(
                    "  written but not committed: {}\n",
                    files.join(", ")
                ));
            }
        }
        for s in &p.skipped_skills {
            let target = s.target.as_deref().unwrap_or("-");
            match &s.skill {
                Some(skill) => out.push_str(&format!(
                    "  skill left as it is: {skill} ({target}): {}\n",
                    s.reason
                )),
                None => out.push_str(&format!("  skills not updated: {target}: {}\n", s.reason)),
            }
        }
        match counts.iter_mut().find(|(w, _)| *w == word) {
            Some((_, c)) => *c += 1,
            None => counts.push((word, 1)),
        }
    }
    for (word, c) in counts {
        out.push_str(&format!("{word}: {c}\n"));
    }
    if !report.applied {
        out.push_str("dry run — re-run with --apply to upgrade and commit\n");
    }
    out
}

fn cmd_serve() -> Result<()> {
    if let Some(info) = runtime::running_daemon() {
        eprintln!(
            "A waggledance daemon is already running (pid {}).",
            info.pid
        );
        std::process::exit(75);
    }
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(crate::daemon::serve())
}

fn cmd_register(path: &Path, name: Option<&str>, json: bool) -> Result<()> {
    let engine = runtime::build_engine()?;
    let project = engine.register(path, name)?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "project_id": project.id, "name": project.name,
                "root_path": project.root_path
            })
        );
    } else {
        println!("Registered '{}' ({})", project.name, project.id);
        println!("  {}", project.root_path.display());
    }
    Ok(())
}

fn cmd_list(json: bool) -> Result<()> {
    let engine = runtime::build_engine()?;
    let projects = engine.list_projects()?;
    if json {
        let arr: Vec<_> = projects
            .iter()
            .map(|p| serde_json::json!({ "id": p.id, "name": p.name, "root_path": p.root_path }))
            .collect();
        println!("{}", serde_json::json!({ "projects": arr }));
    } else if projects.is_empty() {
        println!("No projects registered.");
    } else {
        for p in &projects {
            println!("{:<20} {}", p.id, p.root_path.display());
        }
    }
    Ok(())
}

fn cmd_status(json: bool) -> Result<()> {
    let engine = runtime::build_engine()?;
    let daemon = runtime::running_daemon();
    let projects = engine.list_projects()?;
    let upkeep = crate::upkeep::status(&engine)?;
    let reply_routes = crate::reply::status(&engine)?;
    let stale_runs = crate::reconcile::stale_count(&engine, time::OffsetDateTime::now_utc())?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "running": daemon.is_some(),
                "pid": daemon.as_ref().map(|d| d.pid),
                "version": env!("CARGO_PKG_VERSION"),
                "project_count": projects.len(),
                "upkeep": upkeep,
                "reply_routes": reply_routes,
                "stale_runs": stale_runs,
            })
        );
    } else {
        match &daemon {
            Some(d) => println!("running: pid {}", d.pid),
            None => println!("running: no"),
        }
        println!("projects: {}", projects.len());
        for line in crate::upkeep::status_lines(&upkeep) {
            println!("{line}");
        }
        println!("{}", crate::reply::format_status_line(&reply_routes));
        println!("{}", crate::reconcile::stale_line(stale_runs));
    }
    Ok(())
}

fn cmd_unregister(id: &str) -> Result<()> {
    let engine = runtime::build_engine()?;
    engine.unregister(id)?;
    println!("Unregistered '{id}'.");
    Ok(())
}

fn stop_daemon() -> Option<(u32, bool)> {
    let info = runtime::read_lock()?;
    if runtime::running_daemon().is_none() {
        runtime::remove_lock();
        return Some((info.pid, false));
    }
    #[cfg(unix)]
    let ok = std::process::Command::new("kill")
        .arg(info.pid.to_string())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    #[cfg(not(unix))]
    let ok = std::process::Command::new("taskkill")
        .args(["/PID", &info.pid.to_string(), "/F"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let orphaned = !ok && runtime::running_daemon().is_some();
    if !orphaned {
        runtime::remove_lock();
    }
    Some((info.pid, ok))
}

/// Map `stop_daemon()`'s outcome to `cmd_stop`'s exact printed message: a
/// successful kill, a failed kill (process likely already gone), or no
/// daemon recorded at all.
fn stop_outcome_message(outcome: Option<(u32, bool)>) -> String {
    match outcome {
        Some((pid, true)) => format!("Stopped daemon (pid {pid})."),
        Some((pid, false)) => format!("Could not stop pid {pid}. It may already be gone."),
        None => "No daemon running.".to_string(),
    }
}

/// Map `stop_daemon()`'s outcome to `cmd_restart`'s exact printed message
/// for the stop phase: a daemon was found and a stop was attempted (the
/// kill result itself doesn't change the message here, since restart
/// proceeds to spawn either way), or no daemon was running to begin with.
fn restart_stop_message(outcome: Option<(u32, bool)>) -> String {
    match outcome {
        Some((pid, _)) => format!("Stopped daemon (pid {pid})."),
        None => "No daemon was running.".to_string(),
    }
}

fn cmd_stop() -> Result<()> {
    if let Some(unit) = crate::service::managed() {
        crate::service::stop_unit(&unit.name)?;
        if runtime::running_daemon().is_some() {
            println!("{}", stop_outcome_message(stop_daemon()));
        } else {
            runtime::remove_lock();
            println!("Stopped {}.", unit.name);
        }
        return Ok(());
    }
    println!("{}", stop_outcome_message(stop_daemon()));
    Ok(())
}

fn cmd_restart() -> Result<()> {
    if let Some(unit) = crate::service::managed() {
        if let Some(info) = runtime::running_daemon() {
            if info.pid != unit.main_pid {
                println!("{}", restart_stop_message(stop_daemon()));
                for _ in 0..30 {
                    if runtime::running_daemon().is_none() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if runtime::running_daemon().is_none() {
                    runtime::remove_lock();
                }
            }
        }
        crate::service::restart_unit(&unit.name)?;
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if let (Some(updated), Some(info)) =
                (crate::service::managed(), runtime::running_daemon())
            {
                if updated.main_pid > 0 && info.pid == updated.main_pid {
                    println!("Started daemon (pid {}).", info.pid);
                    return Ok(());
                }
            }
        }
        println!("Started daemon; not yet confirmed up (check `waggledance status`).");
        return Ok(());
    }
    println!("{}", restart_stop_message(stop_daemon()));
    // Wait for the old process to actually exit so the lock is free.
    for _ in 0..30 {
        if runtime::running_daemon().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // Start a fresh daemon fully detached so it outlives this CLI invocation.
    runtime::spawn_daemon_detached()?;
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if let Some(info) = runtime::running_daemon() {
            println!("Started daemon (pid {}).", info.pid);
            return Ok(());
        }
    }
    println!("Started daemon; not yet confirmed up (check `waggledance status`).");
    Ok(())
}

#[cfg(test)]
mod config_edit_tests {
    use super::*;

    #[test]
    fn visual_takes_precedence_over_editor() {
        let resolved = resolve_editor(Some("code".to_string()), Some("vim".to_string()));
        assert_eq!(resolved.program, "code");
        assert!(resolved.args.is_empty());
    }

    #[test]
    fn platform_default_when_neither_set() {
        let resolved = resolve_editor(None, None);
        let expected = if cfg!(windows) { "notepad" } else { "vi" };
        assert_eq!(resolved.program, expected);
        assert!(resolved.args.is_empty());
    }

    #[test]
    fn editor_falls_back_when_visual_unset() {
        let resolved = resolve_editor(None, Some("vim".to_string()));
        assert_eq!(resolved.program, "vim");
        assert!(resolved.args.is_empty());
    }

    #[test]
    fn editor_with_args_splits_program_and_args() {
        let resolved = resolve_editor(Some("code --wait".to_string()), None);
        assert_eq!(resolved.program, "code");
        assert_eq!(resolved.args, vec!["--wait".to_string()]);
        assert_eq!(resolved.display, "code --wait");
    }

    #[test]
    fn valid_toml_reports_saved() {
        let path = Path::new("/tmp/waggledance-test-config.toml");
        let msg = classify_config_edit_outcome(path, Ok(String::new()));
        assert!(msg.starts_with("Saved "));
        assert!(msg.contains("Restart the daemon to apply: waggledance restart"));
    }

    #[test]
    fn invalid_toml_reports_warning() {
        let path = Path::new("/tmp/waggledance-test-config.toml");
        let msg = classify_config_edit_outcome(path, Ok("not = [valid".to_string()));
        assert!(msg.starts_with("Warning: "));
        assert!(msg.contains("is not valid TOML"));
    }

    #[test]
    fn unreadable_file_reports_read_error() {
        let path = Path::new("/tmp/waggledance-test-config.toml");
        let err = std::io::Error::new(std::io::ErrorKind::NotFound, "no such file");
        let msg = classify_config_edit_outcome(path, Err(err));
        assert!(msg.starts_with("Could not re-read "));
    }
}

#[cfg(test)]
mod stop_restart_message_tests {
    use super::*;

    #[test]
    fn stop_outcome_message_reports_success() {
        assert_eq!(
            stop_outcome_message(Some((1234, true))),
            "Stopped daemon (pid 1234)."
        );
    }

    #[test]
    fn stop_outcome_message_reports_failed_kill() {
        assert_eq!(
            stop_outcome_message(Some((1234, false))),
            "Could not stop pid 1234. It may already be gone."
        );
    }

    #[test]
    fn stop_outcome_message_reports_no_daemon() {
        assert_eq!(stop_outcome_message(None), "No daemon running.");
    }

    #[test]
    fn restart_stop_message_reports_stopped_regardless_of_kill_result() {
        assert_eq!(
            restart_stop_message(Some((1234, true))),
            "Stopped daemon (pid 1234)."
        );
        assert_eq!(
            restart_stop_message(Some((1234, false))),
            "Stopped daemon (pid 1234)."
        );
    }

    #[test]
    fn restart_stop_message_reports_no_daemon_was_running() {
        assert_eq!(restart_stop_message(None), "No daemon was running.");
    }
}

#[cfg(test)]
mod bee_upgrade_text_tests {
    use super::*;
    use waggledance_core::bee_upgrade::{Outcome, ProjectUpgrade, UpgradeReport};

    fn project(id: &str, outcome: Outcome) -> ProjectUpgrade {
        ProjectUpgrade {
            id: id.to_string(),
            name: id.to_string(),
            root: PathBuf::from(format!("/r/{id}")),
            branch: Some("main".to_string()),
            from_version: Some("0.9.0".to_string()),
            to_version: Some("1.0.0".to_string()),
            notices: Vec::new(),
            outside_repo: Vec::new(),
            skipped_skills: Vec::new(),
            outcome,
        }
    }

    fn report(applied: bool, dirty: bool, projects: Vec<ProjectUpgrade>) -> UpgradeReport {
        UpgradeReport {
            source_root: PathBuf::from("/src/bee"),
            source_head: Some("abc1234".to_string()),
            source_branch: Some("main".to_string()),
            source_dirty: dirty,
            target_version: Some("1.0.0".to_string()),
            applied,
            skillstation: false,
            skillstation_workspace: None,
            warnings: Vec::new(),
            projects,
        }
    }

    #[test]
    fn dry_run_ends_with_the_apply_hint() {
        let text = render_upgrade_text(&report(
            false,
            false,
            vec![project(
                "p1",
                Outcome::Pending {
                    files: vec!["a".into()],
                },
            )],
        ));
        assert_eq!(
            text.lines().last(),
            Some("dry run — re-run with --apply to upgrade and commit")
        );
        assert!(text.starts_with("bee source: /src/bee @ main abc1234\ntarget: 1.0.0\n"));
        assert!(text.contains("pending: 1"));
    }

    #[test]
    fn upgraded_line_carries_its_commit_sha() {
        let text = render_upgrade_text(&report(
            true,
            false,
            vec![project(
                "p1",
                Outcome::Upgraded {
                    commit: "deadbeef".into(),
                    files: vec!["a".into(), "b".into()],
                },
            )],
        ));
        let line = text.lines().find(|l| l.starts_with("p1")).unwrap();
        assert!(line.contains("upgraded"), "{line}");
        assert!(line.contains("2 files"), "{line}");
        assert!(line.contains("deadbeef"), "{line}");
        assert!(!text.contains("dry run"));
    }

    #[test]
    fn skipped_line_carries_its_reason() {
        let mut p = project(
            "p2",
            Outcome::Skipped {
                reason: "linked worktree".into(),
                files: Vec::new(),
            },
        );
        p.branch = None;
        p.from_version = None;
        let text = render_upgrade_text(&report(false, false, vec![p]));
        let line = text.lines().find(|l| l.starts_with("p2")).unwrap();
        assert!(line.contains("  -  -  skipped"), "{line}");
        assert!(line.contains("linked worktree"), "{line}");
        assert!(text.contains("skipped: 1"));
    }

    #[test]
    fn applied_not_committed_line_carries_its_error() {
        let text = render_upgrade_text(&report(
            true,
            false,
            vec![project(
                "p3",
                Outcome::AppliedNotCommitted {
                    files: vec!["a".into()],
                    error: "commit hook rejected".into(),
                },
            )],
        ));
        let line = text.lines().find(|l| l.starts_with("p3")).unwrap();
        assert!(line.contains("applied_not_committed"), "{line}");
        assert!(line.contains("commit hook rejected"), "{line}");
    }

    #[test]
    fn dirty_source_is_marked_in_the_header() {
        let text = render_upgrade_text(&report(true, true, Vec::new()));
        assert!(text.starts_with("bee source: /src/bee @ main abc1234 (dirty)\n"));
    }
}

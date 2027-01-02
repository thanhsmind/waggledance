use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;
use waggledance_core::config::PaseoConfig;
use waggledance_core::domain::{LeaderHold, Project};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::project_settings::{ProjectPaseo, ProjectPermissions};
use waggledance_core::Engine;

pub const ROLE_LABEL: &str = "waggledance.role=leader";
pub const WD_LABEL: &str = "waggledance.via=wd";
pub const WD_CALLER: &str = "openclaw:wd";
pub const PROJECT_LABEL_KEY: &str = "waggledance.project";
pub const RUN_LABEL_KEY: &str = "waggledance.run";
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum PaseoError {
    #[error("paseo binary `{binary}` could not be started: {message}")]
    Spawn { binary: String, message: String },
    #[error("`{binary} {command}` timed out after {secs}s")]
    Timeout {
        binary: String,
        command: String,
        secs: u64,
    },
    #[error("`{binary} {command}` exited with {status}")]
    Failed {
        binary: String,
        command: String,
        status: String,
    },
    #[error("`{binary} {command}` failed with {code}: {message}")]
    Reported {
        binary: String,
        command: String,
        code: String,
        message: String,
    },
    #[error("no Paseo provider is available and enabled: set [paseo] provider or enable one listed by `paseo provider ls`")]
    NoProvider,
    #[error("`{binary} {command}` printed output that could not be parsed: {message}")]
    Unparsable {
        binary: String,
        command: String,
        message: String,
    },
    #[error("paseo leader lock failed: {0}")]
    Lock(String),
    #[error("paseo prompt file failed: {0}")]
    PromptFile(String),
}

pub type Result<T> = std::result::Result<T, PaseoError>;

impl PaseoError {
    pub fn unreachable(&self) -> bool {
        matches!(
            self,
            PaseoError::Spawn { .. } | PaseoError::Timeout { .. } | PaseoError::Failed { .. }
        )
    }
}

pub async fn answers(paseo: &dyn Paseo) -> bool {
    !matches!(paseo.all_leaders().await, Err(e) if e.unreachable())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentState {
    pub status: String,
    pub archived: bool,
    pub pending_permissions: usize,
    pub permissions: Vec<PendingPermission>,
    pub updated_at: Option<String>,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PendingPermission {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub tool: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Permit {
    pub id: String,
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEnd {
    Completed,
    Permission,
    Other { status: String, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Workspace {
    #[serde(rename = "workspaceId")]
    pub id: String,
    #[serde(default)]
    pub isolation: String,
    #[serde(default)]
    pub cwd: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredWorkspace {
    pub workspace_id: String,
    pub created_at: Option<String>,
    pub archived_at: Option<String>,
    pub is_paseo_owned_worktree: bool,
}

pub fn paseo_home(paseo_home: Option<OsString>) -> Option<PathBuf> {
    paseo_home
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".paseo")))
}

pub fn store_path(home: Option<OsString>) -> Option<PathBuf> {
    paseo_home(home).map(|home| home.join("projects").join("workspaces.json"))
}

fn agent_record(home: &Path, id: &str) -> Option<serde_json::Value> {
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        return None;
    }
    std::fs::read_dir(home.join("agents"))
        .ok()?
        .flatten()
        .find_map(|dir| std::fs::read_to_string(dir.path().join(format!("{id}.json"))).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
}

pub fn record_mode(home: &Path, id: &str) -> Option<String> {
    agent_record(home, id)?
        .pointer("/runtimeInfo/modeId")?
        .as_str()
        .map(str::to_string)
}

pub fn record_status(home: &Path, id: &str) -> (Option<String>, Option<String>) {
    let record = agent_record(home, id);
    let at = |path: &str| {
        let value = record.as_ref()?.pointer(path)?.as_str()?;
        (!value.is_empty()).then(|| value.to_string())
    };
    (at("/lastStatus"), at("/persistence/sessionId"))
}

pub fn record_error(home: &Path, id: &str) -> Option<String> {
    agent_record(home, id)?
        .get("lastError")?
        .as_str()
        .map(str::to_string)
}

const CONTEXT_OVERFLOW: [&str; 5] = [
    "prompt is too long",
    "context_length_exceeded",
    "exceeds the context window",
    "maximum context length",
    "exceeds the maximum number of tokens",
];

pub fn is_context_overflow(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    CONTEXT_OVERFLOW.iter().any(|known| error.contains(known))
}

pub fn read_store(path: &Path) -> Vec<StoredWorkspace> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    pub workspace: String,
    pub cwd: PathBuf,
    pub title: String,
    pub labels: Vec<String>,
    pub env: Vec<String>,
    pub provider: String,
    pub mode: String,
    pub thinking: String,
    pub task: String,
}

#[async_trait]
pub trait Paseo: Send + Sync {
    async fn run_leaders(&self, project_id: &str, run_id: &str) -> Result<Vec<String>>;
    async fn all_leaders(&self) -> Result<Vec<String>>;
    async fn inspect(&self, id: &str) -> Result<AgentState>;
    async fn children(&self, id: &str) -> Result<Vec<String>>;
    async fn workspaces(&self) -> Result<Vec<Workspace>>;
    async fn providers(&self) -> Result<Vec<String>>;
    fn stored_workspaces(&self) -> Vec<StoredWorkspace>;
    async fn create_workspace(&self, path: &Path) -> Result<String>;
    async fn run_and_wait(&self, spec: &RunSpec, timeout: Duration) -> Result<(String, TurnEnd)>;
    async fn send_and_wait(&self, id: &str, text: &str, timeout: Duration) -> Result<TurnEnd>;
    async fn send(&self, id: &str, text: &str) -> Result<()>;
    async fn wait(&self, id: &str, timeout: Duration) -> Result<TurnEnd>;
    async fn logs_since(&self, id: &str, since: &str) -> Result<String>;
    async fn archive(&self, id: &str) -> Result<()>;
    async fn permit(&self, id: &str, req_id: &str, allow: bool) -> Result<()>;
    async fn permits(&self) -> Result<Vec<Permit>>;
    async fn runtime_mode(&self, id: &str) -> Result<Option<String>>;
    async fn set_mode(&self, id: &str, mode: &str) -> Result<()>;
    async fn last_error(&self, _id: &str) -> Result<Option<String>> {
        Ok(None)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModeCheck {
    Skipped,
    Matched,
    Repaired,
    Mismatch { runtime: Option<String> },
}

async fn settled_mode(
    paseo: &dyn Paseo,
    id: &str,
    mode: &str,
    settle: Duration,
    poll: Duration,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + settle;
    loop {
        let runtime = paseo.runtime_mode(id).await.unwrap_or_else(|e| {
            tracing::warn!("could not read leader {id}'s runtime mode: {e}");
            None
        });
        if runtime.as_deref() == Some(mode) || tokio::time::Instant::now() >= deadline {
            return runtime;
        }
        tokio::time::sleep(poll).await;
    }
}

pub async fn ensure_mode(
    paseo: &dyn Paseo,
    id: &str,
    mode: &str,
    settle: Duration,
    poll: Duration,
) -> ModeCheck {
    if mode.is_empty() {
        return ModeCheck::Skipped;
    }
    let runtime = settled_mode(paseo, id, mode, settle, poll).await;
    if runtime.as_deref() == Some(mode) {
        return ModeCheck::Matched;
    }
    if let Err(e) = paseo.set_mode(id, mode).await {
        tracing::warn!("could not set leader {id} to mode {mode}: {e}");
        return ModeCheck::Mismatch { runtime };
    }
    let runtime = settled_mode(paseo, id, mode, settle, poll).await;
    match runtime.as_deref() == Some(mode) {
        true => ModeCheck::Repaired,
        false => ModeCheck::Mismatch { runtime },
    }
}

pub fn delivery_heartbeat_path(data_dir: &Path) -> PathBuf {
    data_dir.join("paseo-delivery.heartbeat")
}

pub fn project_label(project_id: &str) -> String {
    format!("{PROJECT_LABEL_KEY}={project_id}")
}

pub fn run_label(run_id: &str) -> String {
    format!("{RUN_LABEL_KEY}={run_id}")
}

pub fn leaders_args(project_id: &str) -> Vec<String> {
    vec![
        "ls".into(),
        "-g".into(),
        "--label".into(),
        ROLE_LABEL.into(),
        "--label".into(),
        project_label(project_id),
        "--json".into(),
    ]
}

pub fn role_leaders_args() -> Vec<String> {
    vec![
        "ls".into(),
        "-g".into(),
        "--label".into(),
        ROLE_LABEL.into(),
        "--json".into(),
    ]
}

pub fn labelled(mut args: Vec<String>, label: &str) -> Vec<String> {
    let at = args.len() - 1;
    args.splice(at..at, ["--label".to_string(), label.to_string()]);
    args
}

pub const REPLY_PREFIX: &str = "Reply from the user:";
pub const REDO_PREFIX: &str = "Redo requested:";

pub fn is_answer(task: &str) -> bool {
    let body = task_body(task).trim_start();
    body.starts_with(REPLY_PREFIX) || body.starts_with(REDO_PREFIX)
}

pub fn wd_task(corr: &str, task: &str) -> String {
    format!(
        "Task waggledance#{corr} from wd.\n\n\
         When done, run `waggledance mail send --to wd --corr {corr} --kind result` with the \
         body on stdin, carrying four parts: `Done:`, `Proof:`, `Left:`, `Where:`.\n\
         Before mailing `--kind question`, ask this project's bee advisor \
         (`bee dispatch prepare --kind advisor`); mail only what it cannot decide, quoting its \
         answer.\n\n{task}"
    )
}

pub fn wd_corr(task: &str) -> Option<&str> {
    task.lines()
        .next()?
        .strip_prefix("Task waggledance#")?
        .strip_suffix(" from wd.")
}

pub fn route_task(run_id: &str, task: &str) -> String {
    format!(
        "Task waggledance run {run_id} reports back to the conversation that asked for it.\n\n\
         When you need the owner's input, run `waggledance mail send --to route --corr {run_id} --kind question` with the question on stdin.\n\
         When done, run `waggledance mail send --to route --corr {run_id} --kind result` with the body on stdin, carrying four parts: `Done:`, `Proof:`, `Left:`, `Where:`.\n\
         Never paste transcripts or secrets.\n\n{task}"
    )
}

pub fn route_run_id(task: &str) -> Option<&str> {
    task.lines()
        .next()?
        .strip_prefix("Task waggledance run ")?
        .strip_suffix(" reports back to the conversation that asked for it.")
}

pub const STEER_MARKER: &str = "[waggledance steer] Context only, not new work: do not build \
                                it, claim cells for it, or reply with a plan.";

pub fn steer_task(task: &str) -> String {
    format!("{STEER_MARKER}\n\n{task}")
}

pub const HOLD_LINE: &str = "Before ending a turn while work you handed out is still running, \
                             run `waggledance hold --why \"<what it waits for>\"`; when that work \
                             reports, mail your result or run `waggledance hold --release`.";

pub fn with_hold_line(task: &str) -> String {
    match is_steer(task) {
        true => task.to_string(),
        false => format!("{task}\n\n{HOLD_LINE}"),
    }
}

pub struct Held {
    pub why: String,
    pub hold: Option<LeaderHold>,
}

pub async fn held_work(paseo: &dyn Paseo, engine: &Engine, leader: &str) -> Option<Held> {
    match engine.live_hold(leader, &now_rfc3339()) {
        Ok(Some(hold)) => {
            return Some(Held {
                why: format!("held: {}", hold.why),
                hold: Some(hold),
            })
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("could not read leader {leader}'s hold: {e}"),
    }
    match engine.open_question_on_pane(&format!("paseo:{leader}")) {
        Ok(Some(q)) => {
            return Some(Held {
                why: format!(
                    "waiting on the human: question q-{} on corr {}",
                    q.seq, q.corr
                ),
                hold: None,
            })
        }
        Ok(None) => {}
        Err(e) => tracing::warn!("could not read leader {leader}'s open questions: {e}"),
    }
    match paseo.children(leader).await {
        Ok(kids) if !kids.is_empty() => Some(Held {
            why: format!("its Paseo child {} is still running", kids.join(", ")),
            hold: None,
        }),
        Ok(_) => None,
        Err(e) => {
            tracing::warn!("could not list leader {leader}'s children: {e}");
            None
        }
    }
}

pub fn task_body(task: &str) -> &str {
    let task = task
        .strip_suffix(&format!("\n\n{HOLD_LINE}"))
        .unwrap_or(task);
    if let Some(corr) = wd_corr(task) {
        let preamble = wd_task(corr, "");
        return task.strip_prefix(preamble.as_str()).unwrap_or(task);
    }
    if let Some(run_id) = route_run_id(task) {
        let preamble = route_task(run_id, "");
        return task.strip_prefix(preamble.as_str()).unwrap_or(task);
    }
    task
}

pub fn is_steer(task: &str) -> bool {
    task_body(task)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        == Some(STEER_MARKER)
}

pub fn created_age_secs(created: &str) -> Option<u64> {
    let created = created.trim();
    if created == "just now" {
        return Some(0);
    }
    let mut words = created.split_whitespace();
    let count: u64 = words.next()?.parse().ok()?;
    let unit = words.next()?.trim_end_matches('s');
    if words.next()? != "ago" {
        return None;
    }
    let secs = match unit {
        "second" => 1,
        "minute" => 60,
        "hour" => 3_600,
        "day" => 86_400,
        "week" => 604_800,
        "month" => 2_592_000,
        "year" => 31_536_000,
        _ => return None,
    };
    Some(count * secs)
}

pub fn leader_env(run_id: &str, request_id: Option<&str>) -> Vec<String> {
    let mut env = vec![
        "WAGGLEDANCE_ROLE=leader".to_string(),
        format!("WAGGLEDANCE_RUN_ID={run_id}"),
    ];
    if let Some(request) = request_id.filter(|r| !r.is_empty()) {
        let corr = request.split(':').next().unwrap_or(request);
        env.push(format!("WAGGLEDANCE_CORR={corr}"));
    }
    env
}

pub fn run_args(spec: &RunSpec) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "run".into(),
        "--json".into(),
        "--workspace".into(),
        spec.workspace.clone(),
        "--cwd".into(),
        spec.cwd.to_string_lossy().into_owned(),
        "--title".into(),
        spec.title.clone(),
    ];
    for label in &spec.labels {
        args.push("--label".into());
        args.push(label.clone());
    }
    for entry in &spec.env {
        args.push("--env".into());
        args.push(entry.clone());
    }
    for (flag, value) in [
        ("--provider", &spec.provider),
        ("--mode", &spec.mode),
        ("--thinking", &spec.thinking),
    ] {
        if !value.is_empty() {
            args.push(flag.into());
            args.push(value.clone());
        }
    }
    args.push("--".into());
    args.push(spec.task.clone());
    args
}

fn is_startup_log(line: &str) -> bool {
    let Some((clock, _)) = line.split_once(" › ") else {
        return false;
    };
    let b = clock.as_bytes();
    b.len() == 12
        && b.iter().enumerate().all(|(i, c)| match i {
            2 | 5 => *c == b':',
            8 => *c == b'.',
            _ => c.is_ascii_digit(),
        })
}

pub fn resolve_binary(configured: &str, paseo_cli: Option<OsString>) -> String {
    if !configured.is_empty() {
        return configured.to_string();
    }
    match paseo_cli {
        Some(cli) if Path::new(&cli).is_file() => cli.to_string_lossy().into_owned(),
        _ => "paseo".to_string(),
    }
}

const DETECT_TTL: Duration = Duration::from_secs(600);
const NPM_CLI_SUFFIX: &str = "@getpaseo/cli/bin/paseo";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub binary: Option<String>,
    pub rejected: Vec<(String, String)>,
    pub notes: Vec<String>,
}

impl Detection {
    pub fn unavailable(&self) -> String {
        let tried: Vec<String> = self
            .rejected
            .iter()
            .map(|(candidate, why)| format!("`{candidate}` ({why})"))
            .collect();
        format!(
            "no working Paseo CLI found — tried {}; install it with `npm install -g @getpaseo/cli` \
             or set `binary` under `[paseo]` in ~/.waggledance/config.toml",
            tried.join("; ")
        )
    }
}

fn is_npm_cli(path: &Path) -> bool {
    std::fs::canonicalize(path).is_ok_and(|p| p.ends_with(NPM_CLI_SUFFIX))
}

fn is_appimage_wrapper(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    path.extension().is_some_and(|e| e == "AppImage")
        || std::fs::File::open(path)
            .and_then(|f| f.take(4096).read_to_end(&mut head))
            .is_ok()
            && head.starts_with(b"#!")
            && String::from_utf8_lossy(&head).contains(".AppImage")
}

fn mise_clis(root: &Path) -> Vec<PathBuf> {
    let version =
        |name: &str| -> Vec<u64> { name.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let mut found: Vec<(Vec<u64>, PathBuf)> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            (
                version(&e.file_name().to_string_lossy()),
                e.path().join("bin").join("paseo"),
            )
        })
        .filter(|(_, p)| is_npm_cli(p))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

pub fn candidates(
    configured: &str,
    path: Option<OsString>,
    mise_root: Option<PathBuf>,
    paseo_cli: Option<OsString>,
) -> (Vec<String>, Vec<String>) {
    let dirs: Vec<PathBuf> = path.iter().flat_map(std::env::split_paths).collect();
    let npm: Vec<String> = dirs
        .iter()
        .map(|d| d.join("paseo"))
        .filter(|p| is_npm_cli(p))
        .chain(mise_root.map(|m| mise_clis(&m)).unwrap_or_default())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let mut notes = Vec::new();
    let demoted =
        !configured.is_empty() && !npm.is_empty() && is_appimage_wrapper(Path::new(configured));
    if demoted {
        notes.push(format!(
            "configured binary {configured} is an AppImage wrapper; the npm CLI is tried first"
        ));
    }
    let mut ordered = Vec::new();
    if !configured.is_empty() && !demoted {
        ordered.push(configured.to_string());
    }
    ordered.extend(npm);
    if demoted {
        ordered.push(configured.to_string());
    }
    if let Some(cli) = paseo_cli.filter(|c| Path::new(c).is_file()) {
        ordered.push(cli.to_string_lossy().into_owned());
    }
    ordered.push("paseo".to_string());
    let key = |c: &str| {
        let found = if c.contains('/') {
            Some(PathBuf::from(c))
        } else {
            dirs.iter().map(|d| d.join(c)).find(|p| p.is_file())
        };
        found
            .and_then(|p| std::fs::canonicalize(p).ok())
            .map_or_else(|| c.to_string(), |p| p.to_string_lossy().into_owned())
    };
    let mut seen = std::collections::HashSet::new();
    ordered.retain(|c| seen.insert(key(c)));
    (ordered, notes)
}

fn probe(binary: &str) -> std::result::Result<(), String> {
    use std::io::Read;
    let mut child = std::process::Command::new(binary)
        .args(["ls", "-g", "--json"])
        .env_remove("PASEO_AGENT_ID")
        .env_remove("PASEO_AGENT_CWD")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not be started: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    let Ok(buf) = rx.recv_timeout(TIMEOUT) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!(
            "`ls -g --json` timed out after {}s",
            TIMEOUT.as_secs()
        ));
    };
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("`ls -g --json` exited with {status}"));
    }
    parse_document::<Vec<serde_json::Value>>(&String::from_utf8_lossy(&buf))
        .map(|_| ())
        .map_err(|e| format!("`ls -g --json` printed no JSON list: {e}"))
}

pub fn detect(candidates: &[String], notes: Vec<String>) -> Detection {
    let mut rejected = Vec::new();
    for candidate in candidates {
        match probe(candidate) {
            Ok(()) => {
                return Detection {
                    binary: Some(candidate.clone()),
                    rejected,
                    notes,
                }
            }
            Err(why) => rejected.push((candidate.clone(), why)),
        }
    }
    Detection {
        binary: None,
        rejected,
        notes,
    }
}

type Detected = std::collections::HashMap<Vec<String>, (std::time::Instant, Detection)>;
static DETECTED: std::sync::LazyLock<std::sync::Mutex<Detected>> =
    std::sync::LazyLock::new(Default::default);
static FAILING: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<Vec<String>>>> =
    std::sync::LazyLock::new(Default::default);

fn detect_cached(candidates: Vec<String>, notes: Vec<String>) -> Detection {
    let cache = || DETECTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, hit)) = cache().get(&candidates) {
        if at.elapsed() < DETECT_TTL {
            return hit.clone();
        }
    }
    let found = detect(&candidates, notes);
    let failing = || FAILING.lock().unwrap_or_else(|e| e.into_inner());
    match &found.binary {
        Some(binary) => {
            let recovered = failing().remove(&candidates);
            tracing::info!(binary, recovered, rejected = ?found.rejected, notes = ?found.notes, "Paseo CLI detected");
            cache().insert(candidates, (std::time::Instant::now(), found.clone()));
        }
        None if failing().insert(candidates) => {
            tracing::warn!(rejected = ?found.rejected, "no working Paseo CLI found")
        }
        None => tracing::debug!(rejected = ?found.rejected, "no working Paseo CLI found"),
    }
    found
}

pub fn detect_binary(config: &PaseoConfig) -> Detection {
    let (candidates, notes) = candidates(
        &config.binary,
        std::env::var_os("PATH"),
        dirs::home_dir().map(|h| h.join(".local/share/mise/installs/node")),
        std::env::var_os("PASEO_CLI"),
    );
    detect_cached(candidates, notes)
}

pub fn paseo_unavailable(config: &PaseoConfig) -> Option<String> {
    match config.enabled {
        Some(true) => None,
        Some(false) => Some(
            "Paseo leader dispatch is off — `enabled = false` under `[paseo]` in \
             ~/.waggledance/config.toml; remove that line to let waggledance detect the Paseo CLI"
                .to_string(),
        ),
        None => {
            let found = detect_binary(config);
            found.binary.is_none().then(|| found.unavailable())
        }
    }
}

pub fn paseo_available(config: &PaseoConfig) -> bool {
    paseo_unavailable(config).is_none()
}

pub fn command(binary: &str, args: &[String]) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.args(args)
        .env_remove("PASEO_AGENT_ID")
        .env_remove("PASEO_AGENT_CWD")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    cmd
}

pub fn strip_noise(stdout: &str) -> String {
    let mut in_object = false;
    let mut kept = String::new();
    for line in stdout.split_inclusive('\n') {
        let bare = line.trim_end();
        if in_object {
            if bare == "}" {
                in_object = false;
                continue;
            }
            if bare.is_empty() || bare.starts_with(char::is_whitespace) {
                continue;
            }
            in_object = false;
        }
        if is_startup_log(bare) {
            in_object = bare.ends_with('{');
            continue;
        }
        kept.push_str(line);
    }
    kept
}

pub fn document(stdout: &str) -> Option<&str> {
    let mut offset = 0;
    for line in stdout.split_inclusive('\n') {
        if line.starts_with('{') || line.starts_with('[') {
            return Some(&stdout[offset..]);
        }
        offset += line.len();
    }
    None
}

pub fn parse_document<T: serde::de::DeserializeOwned>(
    stdout: &str,
) -> std::result::Result<T, String> {
    let doc = document(stdout).ok_or("no JSON document on stdout")?;
    serde_json::Deserializer::from_str(doc)
        .into_iter::<T>()
        .next()
        .ok_or("empty JSON document")?
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct LogDocument {
    items: Vec<LogItem>,
}

#[derive(Deserialize)]
struct LogItem {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
}

pub const USER_MARK: &str = "[User]";
pub const USER_MORE: &str = "[User]|";

pub fn marked_logs(stdout: &str) -> Option<String> {
    let doc: LogDocument = parse_document(stdout).ok()?;
    let mut text = String::new();
    for item in doc.items {
        if item.text.trim().is_empty() {
            continue;
        }
        match item.kind.as_str() {
            "user_message" => {
                for (at, line) in item.text.lines().enumerate() {
                    let mark = if at == 0 { USER_MARK } else { USER_MORE };
                    text.push_str(&format!("{mark} {line}\n"));
                }
            }
            "reasoning" => text.push_str(&format!("[Thought] {}\n", item.text)),
            _ => text.push_str(&format!("{}\n", item.text)),
        }
    }
    Some(text)
}

pub fn last_id(stdout: &str) -> Option<String> {
    strip_noise(stdout)
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(str::to_string)
}

pub fn parse_listed(stdout: &str) -> std::result::Result<Vec<ListedAgent>, String> {
    parse_document(stdout)
}

pub fn parse_leaders(stdout: &str) -> std::result::Result<Vec<String>, String> {
    Ok(parse_listed(stdout)?.into_iter().map(|a| a.id).collect())
}

pub fn parse_providers(stdout: &str) -> std::result::Result<Vec<String>, String> {
    let listed: Vec<ListedProvider> = parse_document(stdout)?;
    Ok(listed
        .into_iter()
        .filter(|p| p.status == "available" && p.enabled == "Enabled")
        .map(|p| p.provider)
        .collect())
}

pub fn reported_error(output: &str) -> Option<(String, String)> {
    let at = match output.starts_with('{') {
        true => 0,
        false => output.find("\n{")? + 1,
    };
    let doc: ErrorDocument = serde_json::Deserializer::from_str(&output[at..])
        .into_iter()
        .next()?
        .ok()?;
    Some((doc.error.code, doc.error.message))
}

pub fn parse_inspect(stdout: &str) -> std::result::Result<AgentState, String> {
    let i: Inspected = parse_document(stdout)?;
    Ok(AgentState {
        status: i.status,
        archived: i.archived,
        pending_permissions: i.pending_permissions.len(),
        permissions: i.pending_permissions,
        updated_at: i.updated_at,
        parent: i.parent_agent_id,
    })
}

pub fn parse_turn_end(stdout: &str) -> std::result::Result<(String, TurnEnd), String> {
    let t: TurnReport = parse_document(stdout)?;
    let end = match t.status.as_str() {
        "completed" => TurnEnd::Completed,
        "permission" => TurnEnd::Permission,
        _ => TurnEnd::Other {
            status: t.status,
            message: t.message,
        },
    };
    Ok((t.agent_id, end))
}

pub struct PaseoCli {
    config: PaseoConfig,
    fixed: Option<String>,
}

impl PaseoCli {
    pub fn new(config: &PaseoConfig) -> Self {
        Self {
            config: config.clone(),
            fixed: None,
        }
    }

    #[cfg(test)]
    pub fn with_binary(binary: &str) -> Self {
        Self {
            config: PaseoConfig::default(),
            fixed: Some(binary.to_string()),
        }
    }

    async fn binary(&self) -> String {
        if let Some(binary) = &self.fixed {
            return binary.clone();
        }
        let config = self.config.clone();
        tokio::task::spawn_blocking(move || {
            detect_binary(&config)
                .binary
                .unwrap_or_else(|| resolve_binary(&config.binary, std::env::var_os("PASEO_CLI")))
        })
        .await
        .unwrap_or_else(|_| "paseo".to_string())
    }

    async fn exec(&self, args: &[String], timeout: Duration) -> Result<(String, String)> {
        let binary = self.binary().await;
        let command = args.first().cloned().unwrap_or_default();
        let child = self::command(&binary, args)
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| PaseoError::Spawn {
                binary: binary.clone(),
                message: e.to_string(),
            })?;
        let output = tokio::time::timeout(timeout, child.wait_with_output())
            .await
            .map_err(|_| PaseoError::Timeout {
                binary: binary.clone(),
                command: command.clone(),
                secs: timeout.as_secs(),
            })?
            .map_err(|e| PaseoError::Spawn {
                binary: binary.clone(),
                message: e.to_string(),
            })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let reported = reported_error(&stdout)
            .or_else(|| reported_error(&String::from_utf8_lossy(&output.stderr)));
        if let Some((code, message)) = reported {
            return Err(PaseoError::Reported {
                binary,
                command,
                code,
                message,
            });
        }
        if !output.status.success() {
            return Err(PaseoError::Failed {
                binary,
                command,
                status: output.status.to_string(),
            });
        }
        Ok((binary, stdout))
    }

    pub async fn list_labelled(&self, args: &[String]) -> Result<Vec<ListedAgent>> {
        let (binary, out) = self.exec(args, TIMEOUT).await?;
        parse_listed(&out).map_err(|e| unparsable(&binary, "ls", e))
    }

    async fn turn(&self, args: &[String], timeout: Duration) -> Result<(String, TurnEnd)> {
        let (binary, out) = self.exec(args, timeout).await?;
        parse_turn_end(&out).map_err(|e| unparsable(&binary, &args[0], e))
    }
}

fn unparsable(binary: &str, command: &str, message: impl ToString) -> PaseoError {
    PaseoError::Unparsable {
        binary: binary.to_string(),
        command: command.to_string(),
        message: message.to_string(),
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ListedAgent {
    pub id: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub created: Option<String>,
}

#[derive(Deserialize)]
struct ListedProvider {
    provider: String,
    status: String,
    enabled: String,
}

#[derive(Deserialize)]
struct ErrorDocument {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Inspected {
    status: String,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    pending_permissions: Vec<PendingPermission>,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    parent_agent_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TurnReport {
    #[serde(default)]
    agent_id: String,
    status: String,
    #[serde(default)]
    message: String,
}

#[async_trait]
impl Paseo for PaseoCli {
    async fn run_leaders(&self, project_id: &str, run_id: &str) -> Result<Vec<String>> {
        let args = labelled(leaders_args(project_id), &run_label(run_id));
        let (binary, out) = self.exec(&args, TIMEOUT).await?;
        parse_leaders(&out).map_err(|e| unparsable(&binary, "ls", e))
    }

    async fn all_leaders(&self) -> Result<Vec<String>> {
        let (binary, out) = self.exec(&role_leaders_args(), TIMEOUT).await?;
        parse_leaders(&out).map_err(|e| unparsable(&binary, "ls", e))
    }

    async fn inspect(&self, id: &str) -> Result<AgentState> {
        let (binary, out) = self
            .exec(&["inspect".into(), id.into(), "--json".into()], TIMEOUT)
            .await?;
        parse_inspect(&out).map_err(|e| unparsable(&binary, "inspect", e))
    }

    async fn children(&self, id: &str) -> Result<Vec<String>> {
        let (binary, out) = self
            .exec(&["ls".into(), "-g".into(), "--json".into()], TIMEOUT)
            .await?;
        let listed = parse_listed(&out).map_err(|e| unparsable(&binary, "ls", e))?;
        let mut kids = Vec::new();
        for agent in listed
            .into_iter()
            .filter(|a| matches!(a.status.as_str(), "running" | "initializing"))
        {
            let state = self.inspect(&agent.id).await?;
            if !state.archived && state.parent.as_deref() == Some(id) {
                kids.push(agent.id);
            }
        }
        Ok(kids)
    }

    async fn workspaces(&self) -> Result<Vec<Workspace>> {
        let (binary, out) = self
            .exec(&["workspace".into(), "ls".into(), "--json".into()], TIMEOUT)
            .await?;
        parse_document(&out).map_err(|e| unparsable(&binary, "workspace", e))
    }

    async fn providers(&self) -> Result<Vec<String>> {
        let (binary, out) = self
            .exec(&["provider".into(), "ls".into(), "--json".into()], TIMEOUT)
            .await?;
        parse_providers(&out).map_err(|e| unparsable(&binary, "provider", e))
    }

    fn stored_workspaces(&self) -> Vec<StoredWorkspace> {
        store_path(std::env::var_os("PASEO_HOME"))
            .map(|p| read_store(&p))
            .unwrap_or_default()
    }

    async fn create_workspace(&self, path: &Path) -> Result<String> {
        let (binary, out) = self
            .exec(
                &[
                    "workspace".into(),
                    "create".into(),
                    "--path".into(),
                    path.to_string_lossy().into_owned(),
                    "--isolation".into(),
                    "local".into(),
                    "-q".into(),
                ],
                TIMEOUT,
            )
            .await?;
        last_id(&out).ok_or_else(|| unparsable(&binary, "workspace", "no id on stdout"))
    }

    async fn run_and_wait(&self, spec: &RunSpec, timeout: Duration) -> Result<(String, TurnEnd)> {
        self.turn(&run_args(spec), timeout).await
    }

    async fn send_and_wait(&self, id: &str, text: &str, timeout: Duration) -> Result<TurnEnd> {
        let file = PromptFile::write(text)?;
        let args = [
            "send".into(),
            id.into(),
            "--prompt-file".into(),
            file.0.to_string_lossy().into_owned(),
            "--json".into(),
        ];
        Ok(self.turn(&args, timeout).await?.1)
    }

    async fn send(&self, id: &str, text: &str) -> Result<()> {
        let file = PromptFile::write(text)?;
        self.exec(
            &[
                "send".into(),
                id.into(),
                "--prompt-file".into(),
                file.0.to_string_lossy().into_owned(),
                "--no-wait".into(),
            ],
            TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    async fn wait(&self, id: &str, timeout: Duration) -> Result<TurnEnd> {
        let args = [
            "wait".into(),
            id.into(),
            "--timeout".into(),
            timeout.as_secs().to_string(),
            "--json".into(),
        ];
        Ok(self.turn(&args, timeout + TIMEOUT).await?.1)
    }

    async fn logs_since(&self, id: &str, since: &str) -> Result<String> {
        let mut args: Vec<String> = ["logs", id, "--since", since, "--filter", "text", "--json"]
            .map(String::from)
            .to_vec();
        match self.exec(&args, TIMEOUT).await {
            Ok((_, out)) => {
                if let Some(logs) = marked_logs(&out) {
                    return Ok(logs);
                }
            }
            Err(e @ (PaseoError::Spawn { .. } | PaseoError::Timeout { .. })) => return Err(e),
            Err(_) => {}
        }
        args.truncate(args.len() - 1);
        self.exec(&args, TIMEOUT)
            .await
            .map(|(_, out)| strip_noise(&out))
    }

    async fn archive(&self, id: &str) -> Result<()> {
        self.exec(&["archive".into(), id.into(), "--json".into()], TIMEOUT)
            .await
            .map(|_| ())
    }

    async fn permit(&self, id: &str, req_id: &str, allow: bool) -> Result<()> {
        let verb = if allow { "allow" } else { "deny" };
        self.exec(
            &[
                "permit".into(),
                verb.into(),
                id.into(),
                req_id.into(),
                "--json".into(),
            ],
            TIMEOUT,
        )
        .await
        .map(|_| ())
    }

    async fn permits(&self) -> Result<Vec<Permit>> {
        let (binary, out) = self
            .exec(&["permit".into(), "ls".into(), "--json".into()], TIMEOUT)
            .await?;
        parse_document(&out).map_err(|e| unparsable(&binary, "permit", e))
    }

    async fn runtime_mode(&self, id: &str) -> Result<Option<String>> {
        Ok(paseo_home(std::env::var_os("PASEO_HOME")).and_then(|home| record_mode(&home, id)))
    }

    async fn last_error(&self, id: &str) -> Result<Option<String>> {
        Ok(paseo_home(std::env::var_os("PASEO_HOME")).and_then(|home| record_error(&home, id)))
    }

    async fn set_mode(&self, id: &str, mode: &str) -> Result<()> {
        let args = [
            "agent".into(),
            "mode".into(),
            id.into(),
            mode.into(),
            "--json".into(),
        ];
        self.exec(&args, TIMEOUT).await.map(|_| ())
    }
}

struct PromptFile(PathBuf);

impl PromptFile {
    fn write(text: &str) -> Result<Self> {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!(
            "waggledance-paseo-prompt-{}-{:016x}.txt",
            std::process::id(),
            rand::random::<u64>()
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&path)
            .map_err(|e| PaseoError::PromptFile(format!("{}: {e}", path.display())))?;
        let guard = Self(path);
        file.write_all(text.as_bytes())
            .map_err(|e| PaseoError::PromptFile(format!("{}: {e}", guard.0.display())))?;
        Ok(guard)
    }
}

impl Drop for PromptFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Debug)]
pub struct LeaderLock {
    _file: std::fs::File,
}

impl LeaderLock {
    pub async fn acquire(data_dir: &Path, project_id: &str) -> Result<Self> {
        let dir = data_dir.join("paseo-locks");
        let name: String = project_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!("{name}.lock"));
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir).map_err(|e| PaseoError::Lock(e.to_string()))?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .map_err(|e| PaseoError::Lock(format!("{}: {e}", path.display())))?;
            file.lock()
                .map_err(|e| PaseoError::Lock(format!("{}: {e}", path.display())))?;
            Ok(Self { _file: file })
        })
        .await
        .map_err(|e| PaseoError::Lock(e.to_string()))?
    }
}

#[derive(Debug)]
pub struct Start {
    pub workspace: String,
    pub cwd: PathBuf,
    pub title: String,
    pub labels: Vec<String>,
    pub reason: &'static str,
    pub provider: String,
    mode: String,
    thinking: String,
}

impl Start {
    pub fn spec(&self, task: &str, env: Vec<String>) -> RunSpec {
        RunSpec {
            workspace: self.workspace.clone(),
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            labels: self.labels.clone(),
            env,
            provider: self.provider.clone(),
            mode: self.mode.clone(),
            thinking: self.thinking.clone(),
            task: task.to_string(),
        }
    }
}

fn realpath(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn either(file: &Option<String>, global: &str) -> String {
    file.clone()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| global.to_string())
}

pub fn leader_mode(config: &PaseoConfig, settings: &ProjectPaseo, project_id: &str) -> String {
    let explicit = settings.mode.as_ref().is_some_and(|m| !m.is_empty());
    let pilot = config.safe_mode_pilot.iter().any(|p| p == project_id);
    match (explicit, pilot) {
        (false, true) => config.safe_mode.clone(),
        _ => either(&settings.mode, &config.mode),
    }
}

pub fn check_mode_allowed(
    mode: &str,
    permissions: &ProjectPermissions,
) -> std::result::Result<(), String> {
    let allowed = &permissions.allowed_modes;
    if mode.is_empty() || allowed.is_empty() || allowed.iter().any(|a| a == mode) {
        return Ok(());
    }
    Err(format!(
        "leader mode {mode} is not in this project's allowed_modes [{}] ({})",
        allowed.join(", "),
        waggledance_core::project_settings::FILE_NAME
    ))
}

pub fn filter_env(env: Vec<String>, permissions: &ProjectPermissions) -> Vec<String> {
    let allow = &permissions.env_allow;
    env.into_iter()
        .filter(|entry| {
            let key = entry.split('=').next().unwrap_or(entry);
            key != "WAGGLEDANCE_HOME" && (allow.is_empty() || allow.iter().any(|a| a == key))
        })
        .collect()
}

pub async fn resolve_leader(
    paseo: &dyn Paseo,
    config: &PaseoConfig,
    settings: &ProjectPaseo,
    project: &Project,
    run_id: &str,
    wd: bool,
) -> Result<Start> {
    let mut provider = either(&settings.provider, &config.provider);
    if provider.is_empty() {
        provider = paseo
            .providers()
            .await?
            .into_iter()
            .next()
            .ok_or(PaseoError::NoProvider)?;
    }
    let configured = settings
        .workspace
        .clone()
        .filter(|w| !w.is_empty())
        .map(|w| (w, "file"))
        .or_else(|| {
            config
                .workspace_for(&project.id, &project.name)
                .map(|w| (w.to_string(), "deprecated-entry"))
        });
    let (workspace, reason) = match configured {
        Some(found) => found,
        None => pick_workspace(paseo, &project.root_path).await?,
    };
    Ok(Start {
        workspace,
        cwd: project.root_path.clone(),
        title: format!("{} leader", project.name),
        labels: [
            ROLE_LABEL.to_string(),
            project_label(&project.id),
            run_label(run_id),
        ]
        .into_iter()
        .chain(wd.then(|| WD_LABEL.to_string()))
        .collect(),
        reason,
        provider,
        mode: leader_mode(config, settings, &project.id),
        thinking: either(&settings.thinking, &config.thinking),
    })
}

async fn pick_workspace(paseo: &dyn Paseo, root: &Path) -> Result<(String, &'static str)> {
    let real = realpath(root);
    let created: std::collections::HashMap<String, String> = paseo
        .stored_workspaces()
        .into_iter()
        .filter_map(|w| Some((w.workspace_id, w.created_at?)))
        .collect();
    let picked = paseo
        .workspaces()
        .await?
        .into_iter()
        .filter(|w| w.isolation == "local" && realpath(Path::new(&w.cwd)) == real)
        .map(|w| (created.get(&w.id).cloned(), w.id))
        .min_by(|a, b| match (&a.0, &b.0) {
            (Some(x), Some(y)) => x.cmp(y).then_with(|| a.1.cmp(&b.1)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.1.cmp(&b.1),
        });
    Ok(match picked {
        Some((Some(_), id)) => (id, "oldest"),
        Some((None, id)) => (id, "lowest-id"),
        None => (paseo.create_workspace(root).await?, "created"),
    })
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Call {
        RunLeaders(String, String),
        Inspect(String),
        Children(String),
        Workspaces,
        Providers,
        CreateWorkspace(PathBuf),
        Run(RunSpec),
        SendAndWait(String, String),
        Send(String, String),
        Wait(String),
        LogsSince(String, String),
        Archive(String),
        Permit(String, String, bool),
        Permits,
        RuntimeMode(String),
        SetMode(String, String),
        RunDone(String),
    }

    #[derive(Default)]
    pub struct FakeState {
        pub runs: HashMap<String, Vec<String>>,
        pub agents: HashMap<String, AgentState>,
        pub workspaces: Vec<Workspace>,
        pub workspaces_fail: bool,
        pub no_providers: bool,
        pub failing_providers: std::collections::HashSet<String>,
        pub store: Vec<StoredWorkspace>,
        pub logs: HashMap<String, String>,
        pub turn_ends: VecDeque<Option<TurnEnd>>,
        pub permits: Vec<Permit>,
        pub modes: HashMap<String, VecDeque<Option<String>>>,
        pub stuck: std::collections::HashSet<String>,
        pub labelled: HashMap<String, Vec<String>>,
        pub archive_fails: std::collections::HashSet<String>,
        pub permit_fails: bool,
        pub appear_after: Duration,
        pub run_after: Duration,
        pub gone_after_run: bool,
        pub children: HashMap<String, Vec<String>>,
        pub errors: HashMap<String, String>,
        pub down: bool,
        pub calls: Vec<Call>,
    }

    #[derive(Default)]
    pub struct FakePaseo {
        pub state: Mutex<FakeState>,
    }

    impl FakePaseo {
        pub fn calls(&self) -> Vec<Call> {
            self.state.lock().unwrap().calls.clone()
        }

        pub fn add_leader(&self, id: &str, status: &str, archived: bool) {
            let mut s = self.state.lock().unwrap();
            s.agents.insert(
                id.to_string(),
                AgentState {
                    status: status.to_string(),
                    archived,
                    pending_permissions: 0,
                    permissions: Vec::new(),
                    updated_at: None,
                    parent: None,
                },
            );
            s.modes
                .entry(id.to_string())
                .or_insert_with(|| VecDeque::from([Some("bypassPermissions".to_string())]));
        }

        pub fn add_run_leader(&self, project_id: &str, run_id: &str, id: &str, status: &str) {
            self.add_leader(id, status, false);
            self.state
                .lock()
                .unwrap()
                .runs
                .entry(format!("{project_id}:{run_id}"))
                .or_default()
                .push(id.to_string());
        }

        pub fn archived(&self, id: &str) -> bool {
            let s = self.state.lock().unwrap();
            s.agents.get(id).is_some_and(|a| a.archived)
        }

        pub fn add_listed_leader(&self, id: &str, status: &str, updated_at: Option<&str>) {
            self.add_leader(id, status, false);
            self.set_updated_at(id, updated_at);
            self.label(id, ROLE_LABEL);
        }

        pub fn set_updated_at(&self, id: &str, updated_at: Option<&str>) {
            let mut s = self.state.lock().unwrap();
            if let Some(a) = s.agents.get_mut(id) {
                a.updated_at = updated_at.map(str::to_string);
            }
        }

        pub fn label(&self, id: &str, label: &str) {
            let mut s = self.state.lock().unwrap();
            let labels = s.labelled.entry(id.to_string()).or_default();
            if !labels.iter().any(|l| l == label) {
                labels.push(label.to_string());
            }
        }

        pub fn fail_archive(&self, id: &str) {
            self.state
                .lock()
                .unwrap()
                .archive_fails
                .insert(id.to_string());
        }

        pub fn script_modes(&self, id: &str, modes: &[Option<&str>], stuck: bool) {
            let mut s = self.state.lock().unwrap();
            s.modes.insert(
                id.to_string(),
                modes.iter().map(|m| m.map(str::to_string)).collect(),
            );
            if stuck {
                s.stuck.insert(id.to_string());
            }
        }

        pub fn push_turn_end(&self, end: TurnEnd) {
            self.state.lock().unwrap().turn_ends.push_back(Some(end));
        }

        pub fn push_timeout(&self) {
            self.state.lock().unwrap().turn_ends.push_back(None);
        }

        pub fn set_status(&self, id: &str, status: &str) {
            if let Some(a) = self.state.lock().unwrap().agents.get_mut(id) {
                a.status = status.to_string();
            }
        }

        pub fn set_permissions(&self, id: &str, tools: &[&str]) {
            if let Some(a) = self.state.lock().unwrap().agents.get_mut(id) {
                a.permissions = tools
                    .iter()
                    .enumerate()
                    .map(|(i, tool)| PendingPermission {
                        id: format!("permission-{i}"),
                        tool: tool.to_string(),
                    })
                    .collect();
                a.pending_permissions = a.permissions.len();
            }
        }

        fn next_turn_end(&self, command: &str) -> Result<TurnEnd> {
            match self.state.lock().unwrap().turn_ends.pop_front() {
                Some(Some(end)) => Ok(end),
                Some(None) => Err(PaseoError::Timeout {
                    binary: "fake".into(),
                    command: command.into(),
                    secs: 3600,
                }),
                None => Ok(TurnEnd::Completed),
            }
        }

        pub fn add_workspace(&self, id: &str, isolation: &str, cwd: &Path) {
            self.state.lock().unwrap().workspaces.push(Workspace {
                id: id.to_string(),
                isolation: isolation.to_string(),
                cwd: cwd.to_string_lossy().into_owned(),
            });
        }

        fn record(&self, call: Call) {
            self.state.lock().unwrap().calls.push(call);
        }

        pub fn set_down(&self, down: bool) {
            self.state.lock().unwrap().down = down;
        }

        fn refused(&self, command: &str) -> Result<()> {
            if self.state.lock().unwrap().down {
                return Err(PaseoError::Failed {
                    binary: "fake".into(),
                    command: command.into(),
                    status: "exit status: 1".into(),
                });
            }
            Ok(())
        }
    }

    #[async_trait]
    impl Paseo for FakePaseo {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> Result<Vec<String>> {
            self.record(Call::RunLeaders(project_id.to_string(), run_id.to_string()));
            tokio::task::yield_now().await;
            let s = self.state.lock().unwrap();
            Ok(s.runs
                .get(&format!("{project_id}:{run_id}"))
                .cloned()
                .unwrap_or_default())
        }

        async fn all_leaders(&self) -> Result<Vec<String>> {
            self.refused("ls")?;
            let s = self.state.lock().unwrap();
            let mut ids: Vec<String> = s
                .labelled
                .iter()
                .filter(|(_, labels)| labels.iter().any(|l| l == ROLE_LABEL))
                .map(|(id, _)| id.clone())
                .collect();
            ids.sort();
            Ok(ids)
        }

        async fn inspect(&self, id: &str) -> Result<AgentState> {
            self.record(Call::Inspect(id.to_string()));
            self.refused("inspect")?;
            let s = self.state.lock().unwrap();
            s.agents.get(id).cloned().ok_or_else(|| PaseoError::Failed {
                binary: "fake".into(),
                command: "inspect".into(),
                status: "no such agent".into(),
            })
        }

        async fn last_error(&self, id: &str) -> Result<Option<String>> {
            Ok(self.state.lock().unwrap().errors.get(id).cloned())
        }

        async fn children(&self, id: &str) -> Result<Vec<String>> {
            self.record(Call::Children(id.to_string()));
            Ok(self
                .state
                .lock()
                .unwrap()
                .children
                .get(id)
                .cloned()
                .unwrap_or_default())
        }

        async fn workspaces(&self) -> Result<Vec<Workspace>> {
            self.record(Call::Workspaces);
            self.refused("workspace")?;
            let s = self.state.lock().unwrap();
            if s.workspaces_fail {
                return Err(PaseoError::Failed {
                    binary: "fake".into(),
                    command: "workspace".into(),
                    status: "exit status: 1".into(),
                });
            }
            Ok(s.workspaces.clone())
        }

        fn stored_workspaces(&self) -> Vec<StoredWorkspace> {
            self.state.lock().unwrap().store.clone()
        }

        async fn providers(&self) -> Result<Vec<String>> {
            self.record(Call::Providers);
            if self.state.lock().unwrap().no_providers {
                return Ok(Vec::new());
            }
            Ok(vec!["claude".into(), "codex".into()])
        }

        async fn create_workspace(&self, path: &Path) -> Result<String> {
            self.record(Call::CreateWorkspace(path.to_path_buf()));
            let id = format!("wks_new{}", self.state.lock().unwrap().workspaces.len());
            self.add_workspace(&id, "local", path);
            Ok(id)
        }

        async fn run_and_wait(
            &self,
            spec: &RunSpec,
            _timeout: Duration,
        ) -> Result<(String, TurnEnd)> {
            self.record(Call::Run(spec.clone()));
            self.refused("run")?;
            if self
                .state
                .lock()
                .unwrap()
                .failing_providers
                .contains(&spec.provider)
            {
                return Err(PaseoError::Reported {
                    binary: "fake".into(),
                    command: "run".into(),
                    code: "provider_error".into(),
                    message: format!("{} is down", spec.provider),
                });
            }
            tokio::task::yield_now().await;
            let (appear_after, run_after) = {
                let s = self.state.lock().unwrap();
                (s.appear_after, s.run_after)
            };
            tokio::time::sleep(appear_after).await;
            let id = format!("agent-{}", self.state.lock().unwrap().agents.len() + 1);
            if !spec.mode.is_empty() {
                self.state
                    .lock()
                    .unwrap()
                    .modes
                    .entry(id.clone())
                    .or_insert_with(|| VecDeque::from([Some(spec.mode.clone())]));
            }
            let project = spec
                .labels
                .iter()
                .find_map(|l| l.strip_prefix(&format!("{PROJECT_LABEL_KEY}=")))
                .unwrap_or_default()
                .to_string();
            let run = spec
                .labels
                .iter()
                .find_map(|l| l.strip_prefix(&format!("{RUN_LABEL_KEY}=")))
                .unwrap_or_default()
                .to_string();
            self.add_leader(&id, "idle", false);
            self.state
                .lock()
                .unwrap()
                .labelled
                .insert(id.clone(), spec.labels.clone());
            self.state
                .lock()
                .unwrap()
                .runs
                .entry(format!("{project}:{run}"))
                .or_default()
                .push(id.clone());
            tokio::time::sleep(run_after).await;
            {
                let mut s = self.state.lock().unwrap();
                if s.gone_after_run {
                    if let Some(a) = s.agents.get_mut(&id) {
                        a.archived = true;
                    }
                }
            }
            self.record(Call::RunDone(id.clone()));
            Ok((id, self.next_turn_end("run")?))
        }

        async fn send_and_wait(&self, id: &str, text: &str, _timeout: Duration) -> Result<TurnEnd> {
            self.record(Call::SendAndWait(id.to_string(), text.to_string()));
            self.next_turn_end("send")
        }

        async fn send(&self, id: &str, text: &str) -> Result<()> {
            self.record(Call::Send(id.to_string(), text.to_string()));
            Ok(())
        }

        async fn wait(&self, id: &str, _timeout: Duration) -> Result<TurnEnd> {
            self.record(Call::Wait(id.to_string()));
            self.refused("wait")?;
            self.next_turn_end("wait")
        }

        async fn logs_since(&self, id: &str, since: &str) -> Result<String> {
            self.record(Call::LogsSince(id.to_string(), since.to_string()));
            Ok(self
                .state
                .lock()
                .unwrap()
                .logs
                .get(id)
                .cloned()
                .unwrap_or_default())
        }

        async fn archive(&self, id: &str) -> Result<()> {
            self.record(Call::Archive(id.to_string()));
            let mut s = self.state.lock().unwrap();
            if s.archive_fails.contains(id) {
                return Err(PaseoError::Failed {
                    binary: "fake".into(),
                    command: "archive".into(),
                    status: "exit status: 1".into(),
                });
            }
            if let Some(a) = s.agents.get_mut(id) {
                a.archived = true;
            }
            Ok(())
        }

        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> Result<()> {
            self.record(Call::Permit(id.to_string(), req_id.to_string(), allow));
            if self.state.lock().unwrap().permit_fails {
                return Err(PaseoError::Timeout {
                    binary: "fake".into(),
                    command: "permit".into(),
                    secs: 15,
                });
            }
            Ok(())
        }

        async fn permits(&self) -> Result<Vec<Permit>> {
            self.record(Call::Permits);
            Ok(self.state.lock().unwrap().permits.clone())
        }

        async fn runtime_mode(&self, id: &str) -> Result<Option<String>> {
            self.record(Call::RuntimeMode(id.to_string()));
            let mut s = self.state.lock().unwrap();
            Ok(match s.modes.get_mut(id) {
                Some(q) if q.len() > 1 => q.pop_front().flatten(),
                Some(q) => q.front().cloned().flatten(),
                None => None,
            })
        }

        async fn set_mode(&self, id: &str, mode: &str) -> Result<()> {
            self.record(Call::SetMode(id.to_string(), mode.to_string()));
            let mut s = self.state.lock().unwrap();
            if !s.stuck.contains(id) {
                s.modes
                    .insert(id.to_string(), VecDeque::from([Some(mode.to_string())]));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{Call, FakePaseo};
    use super::*;
    use std::sync::Arc;
    use waggledance_core::config::PaseoLeader;

    fn project(root: &Path) -> Project {
        Project {
            id: "proj-1".into(),
            name: "proj".into(),
            root_path: root.to_path_buf(),
            created_at: String::new(),
            last_seen_at: String::new(),
            orchestration_enabled: true,
        }
    }

    async fn leader(fake: &FakePaseo, root: &Path, run_id: &str, wd: bool) -> Start {
        resolve_leader(
            fake,
            &PaseoConfig::default(),
            &ProjectPaseo::default(),
            &project(root),
            run_id,
            wd,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn an_idle_leader_is_never_reused_and_a_new_one_carries_the_run_label() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_run_leader("proj-1", "run-0", "an-idle-leader", "idle");
        fake.add_workspace("wks_root", "local", dir.path());
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert_eq!(s.workspace, "wks_root");
        assert_eq!(s.title, "proj leader");
        assert_eq!(
            s.labels,
            vec![
                "waggledance.role=leader".to_string(),
                "waggledance.project=proj-1".to_string(),
                "waggledance.run=run-1".to_string()
            ]
        );
        assert_eq!(s.cwd, dir.path());
        assert!(fake.calls().iter().all(|c| !matches!(c, Call::Inspect(_))));
    }

    #[tokio::test]
    async fn each_run_of_one_project_resolves_its_own_start_spec() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_root", "local", dir.path());
        let one = leader(&fake, dir.path(), "run-1", false).await;
        let two = leader(&fake, dir.path(), "run-2", false).await;
        assert!(one.labels.iter().any(|l| l == "waggledance.run=run-1"));
        assert!(two.labels.iter().any(|l| l == "waggledance.run=run-2"));
    }

    #[tokio::test]
    async fn a_configured_workspace_wins_over_a_root_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_root", "local", dir.path());
        let config = PaseoConfig {
            leaders: vec![PaseoLeader {
                project: "proj".into(),
                workspace: "wks_cfg".into(),
            }],
            ..PaseoConfig::default()
        };
        let s = resolve_leader(
            &fake,
            &config,
            &ProjectPaseo::default(),
            &project(dir.path()),
            "run-1",
            false,
        )
        .await
        .unwrap();
        assert_eq!(
            (s.workspace.as_str(), s.reason),
            ("wks_cfg", "deprecated-entry")
        );
        assert!(!fake.calls().contains(&Call::Workspaces));
    }

    #[tokio::test]
    async fn several_root_workspaces_pick_the_oldest_from_the_store_without_refusing() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        for id in ["wks_fixture_a", "wks_fixture_b", "wks_fixture_c"] {
            fake.add_workspace(id, "local", dir.path());
        }
        fake.add_workspace("wks_fixture_wt", "worktree", dir.path());
        fake.state.lock().unwrap().store = store_fixture();
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert_eq!(
            (s.workspace.as_str(), s.reason),
            ("wks_fixture_b", "oldest")
        );
    }

    #[tokio::test]
    async fn without_a_store_the_lowest_id_at_the_root_wins() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_b", "local", dir.path());
        fake.add_workspace("wks_a", "local", &dir.path().join("."));
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert_eq!((s.workspace.as_str(), s.reason), ("wks_a", "lowest-id"));
    }

    #[tokio::test]
    async fn the_project_file_workspace_and_model_override_the_pick_and_the_global_block() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_fixture_b", "local", dir.path());
        fake.state.lock().unwrap().store = store_fixture();
        let config = PaseoConfig {
            provider: "codex".into(),
            mode: "default".into(),
            leaders: vec![PaseoLeader {
                project: "proj".into(),
                workspace: "wks_cfg".into(),
            }],
            ..PaseoConfig::default()
        };
        let settings = ProjectPaseo {
            workspace: Some("wks_file".into()),
            provider: Some("claude".into()),
            ..ProjectPaseo::default()
        };
        let s = resolve_leader(
            &fake,
            &config,
            &settings,
            &project(dir.path()),
            "run-1",
            false,
        )
        .await
        .unwrap();
        assert_eq!((s.workspace.as_str(), s.reason), ("wks_file", "file"));
        let spec = s.spec("t", Vec::new());
        assert_eq!(
            (spec.provider.as_str(), spec.mode.as_str()),
            ("claude", "default")
        );
        assert!(!fake.calls().contains(&Call::Workspaces));
        assert!(!fake.calls().contains(&Call::Providers));
    }

    #[tokio::test]
    async fn without_a_configured_provider_the_first_available_one_starts_the_leader() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_a", "local", dir.path());
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert_eq!(s.spec("t", Vec::new()).provider, "claude");
        fake.state.lock().unwrap().no_providers = true;
        let err = resolve_leader(
            &fake,
            &PaseoConfig::default(),
            &ProjectPaseo::default(),
            &project(dir.path()),
            "run-1",
            false,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, PaseoError::NoProvider), "{err}");
        assert!(err.to_string().contains("paseo provider ls"), "{err}");
        assert_eq!(
            fake.calls()
                .iter()
                .filter(|c| matches!(c, Call::Workspaces))
                .count(),
            1
        );
    }

    fn store_fixture() -> Vec<StoredWorkspace> {
        read_store(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("testdata/fixtures/paseo-0.11.2/workspaces-store.json"),
        )
    }

    #[test]
    fn the_store_lives_under_paseo_home_and_parses_the_fixture() {
        assert_eq!(
            store_path(Some("/srv/ph".into())),
            Some(PathBuf::from("/srv/ph/projects/workspaces.json"))
        );
        let store = store_fixture();
        assert_eq!(store.len(), 5);
        assert!(store
            .iter()
            .any(|w| w.workspace_id == "wks_fixture_archived" && w.archived_at.is_some()));
        assert!(store
            .iter()
            .any(|w| w.workspace_id == "wks_fixture_owned" && w.is_paseo_owned_worktree));
        assert!(read_store(Path::new("/nonexistent/workspaces.json")).is_empty());
    }

    #[tokio::test]
    async fn no_workspace_at_the_root_creates_one_there_and_runs_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_other", "local", other.path());
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert!(fake
            .calls()
            .contains(&Call::CreateWorkspace(dir.path().to_path_buf())));
        let ws = s.workspace.clone();
        assert_ne!(ws, "wks_other");
        let (id, _) = fake
            .run_and_wait(&s.spec("do it", Vec::new()), Duration::from_secs(1))
            .await
            .unwrap();
        let runs: Vec<RunSpec> = fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].workspace, ws);
        assert_eq!(runs[0].task, "do it");
        assert!(!id.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_runs_each_start_their_own_leader() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(FakePaseo::default());
        fake.add_workspace("wks_root", "local", dir.path());
        let mut handles = Vec::new();
        for n in 0..4 {
            let fake = fake.clone();
            let root = dir.path().to_path_buf();
            handles.push(tokio::spawn(async move {
                let run_id = format!("run-{n}");
                let s = resolve_leader(
                    &*fake,
                    &PaseoConfig::default(),
                    &ProjectPaseo::default(),
                    &project(&root),
                    &run_id,
                    false,
                )
                .await
                .unwrap();
                fake.run_and_wait(&s.spec("task", Vec::new()), Duration::from_secs(1))
                    .await
                    .unwrap();
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        let runs = fake
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::Run(_)))
            .count();
        assert_eq!(runs, 4);
        for n in 0..4 {
            let found = fake
                .run_leaders("proj-1", &format!("run-{n}"))
                .await
                .unwrap();
            assert_eq!(found.len(), 1, "run-{n} has its own leader: {found:?}");
        }
    }

    fn spec(provider: &str, mode: &str, thinking: &str, task: &str) -> RunSpec {
        RunSpec {
            workspace: "wks_1".into(),
            cwd: PathBuf::from("/root/proj"),
            title: "proj leader".into(),
            labels: vec![ROLE_LABEL.into(), project_label("proj-1")],
            env: leader_env("run-1", Some("t-abc:2")),
            provider: provider.into(),
            mode: mode.into(),
            thinking: thinking.into(),
            task: task.into(),
        }
    }

    #[test]
    fn run_argv_carries_workspace_cwd_labels_title_and_dashdash_before_the_task() {
        let args = run_args(&spec("", "", "", "--rm -rf; $(x)"));
        let pair = |flag: &str, value: &str| args.windows(2).any(|w| w[0] == flag && w[1] == value);
        assert_eq!(&args[..2], &["run", "--json"]);
        assert!(!args.iter().any(|a| a == "-d" || a == "-q"), "{args:?}");
        assert!(pair("--workspace", "wks_1"));
        assert!(pair("--cwd", "/root/proj"));
        assert!(pair("--title", "proj leader"));
        assert!(pair("--label", "waggledance.role=leader"));
        assert!(pair("--label", "waggledance.project=proj-1"));
        assert_eq!(&args[args.len() - 2..], &["--", "--rm -rf; $(x)"]);
        assert!(pair("--env", "WAGGLEDANCE_ROLE=leader"));
        assert!(pair("--env", "WAGGLEDANCE_RUN_ID=run-1"));
        assert!(pair("--env", "WAGGLEDANCE_CORR=t-abc"));
    }

    #[test]
    fn env_flags_sit_after_the_labels_and_before_the_provider_flags_and_dashdash() {
        let args = run_args(&spec("claude", "default", "high", "--env X=y"));
        let envs: Vec<usize> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == "--env")
            .map(|(i, _)| i)
            .collect();
        assert_eq!(envs.len(), 3, "{args:?}");
        let dashdash = args.iter().position(|a| a == "--").unwrap();
        let last_label = args.iter().rposition(|a| a == "--label").unwrap();
        let provider = args.iter().position(|a| a == "--provider").unwrap();
        assert!(envs
            .iter()
            .all(|&i| i > last_label && i < provider && i + 1 < dashdash));
        assert_eq!(&args[dashdash..], &["--", "--env X=y"]);
    }

    #[test]
    fn leader_env_drops_the_request_suffix_and_omits_corr_without_a_request() {
        assert_eq!(
            leader_env("run-9", Some("t-abc:2")),
            [
                "WAGGLEDANCE_ROLE=leader",
                "WAGGLEDANCE_RUN_ID=run-9",
                "WAGGLEDANCE_CORR=t-abc"
            ]
        );
        for none in [None, Some("")] {
            let env = leader_env("run-9", none);
            assert_eq!(env, ["WAGGLEDANCE_ROLE=leader", "WAGGLEDANCE_RUN_ID=run-9"]);
        }
        let args = run_args(&RunSpec {
            env: leader_env("run-9", None),
            ..spec("", "", "", "t")
        });
        assert!(
            !args.iter().any(|a| a.starts_with("WAGGLEDANCE_CORR")),
            "{args:?}"
        );
    }

    #[test]
    fn empty_provider_mode_thinking_pass_no_flag() {
        let args = run_args(&spec("", "", "", "t"));
        for flag in ["--provider", "--mode", "--thinking"] {
            assert!(!args.iter().any(|a| a == flag), "{flag} in {args:?}");
        }
        let args = run_args(&spec("claude/opus", "plan", "high", "t"));
        let pair = |flag: &str, value: &str| args.windows(2).any(|w| w[0] == flag && w[1] == value);
        assert!(pair("--provider", "claude/opus"));
        assert!(pair("--mode", "plan"));
        assert!(pair("--thinking", "high"));
        assert_eq!(&args[args.len() - 2..], &["--", "t"]);
    }

    #[tokio::test]
    async fn a_wd_run_starts_a_via_wd_leader_beside_a_non_wd_one() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_leader("an-existing-wd-leader", "idle", false);
        fake.add_workspace("wks_root", "local", dir.path());
        let s = leader(&fake, dir.path(), "run-1", true).await;
        assert_eq!(
            s.labels,
            vec![
                "waggledance.role=leader".to_string(),
                "waggledance.project=proj-1".to_string(),
                "waggledance.run=run-1".to_string(),
                "waggledance.via=wd".to_string()
            ]
        );
        assert!(fake.calls().iter().all(|c| !matches!(c, Call::Inspect(_))));
    }

    #[tokio::test]
    async fn a_non_wd_run_skips_a_via_wd_leader() {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_leader("wd-lead", "idle", false);
        fake.add_workspace("wks_root", "local", dir.path());
        let s = leader(&fake, dir.path(), "run-1", false).await;
        assert!(!s.labels.iter().any(|l| l == WD_LABEL), "{:?}", s.labels);
    }

    #[test]
    fn a_wd_task_carries_its_corr_and_the_mail_and_advisor_rules() {
        let task = wd_task("c-7", "fix the build\nsecond line");
        assert!(
            task.starts_with("Task waggledance#c-7 from wd.\n\n"),
            "{task}"
        );
        assert!(
            task.contains("waggledance mail send --to wd --corr c-7 --kind result"),
            "{task}"
        );
        assert!(
            task.contains("bee dispatch prepare --kind advisor"),
            "{task}"
        );
        assert!(task.ends_with("\n\nfix the build\nsecond line"), "{task}");
        assert_eq!(wd_corr(&task), Some("c-7"));
        assert_eq!(wd_corr("fix the build"), None);
        assert_eq!(
            labelled(leaders_args("proj-1"), WD_LABEL)[6..],
            ["--label", "waggledance.via=wd", "--json"]
        );
    }

    #[test]
    fn route_task_carries_run_id_and_mail_instructions() {
        let task = route_task("run-42", "check tests");
        assert!(
            task.starts_with(
                "Task waggledance run run-42 reports back to the conversation that asked for it.\n\n"
            ),
            "{task}"
        );
        assert!(
            task.contains("waggledance mail send --to route --corr run-42 --kind question"),
            "{task}"
        );
        assert!(
            task.contains("waggledance mail send --to route --corr run-42 --kind result"),
            "{task}"
        );
        assert!(
            task.contains("Never paste transcripts or secrets."),
            "{task}"
        );
        assert!(task.ends_with("\n\ncheck tests"), "{task}");
        assert_eq!(task_body(&task), "check tests");
    }

    #[test]
    fn text_stored_by_an_older_version_still_routes_and_stays_a_steer() {
        let steer = "[waggledance steer] Context only, not new work: do not build it, claim \
                     cells for it, or reply with a plan.\n\nnearby: run-9\nshared file";
        let wd = format!(
            "Task waggledance#t-1a2b3c from wd.\n\n\
             When done, run `waggledance mail send --to wd --corr t-1a2b3c --kind result` with \
             the body on stdin, carrying four parts: `Done:`, `Proof:`, `Left:`, `Where:`.\n\
             Before mailing `--kind question`, ask this project's bee advisor (`bee dispatch \
             prepare --kind advisor`); mail only what it cannot decide, quoting its answer.\n\n\
             {steer}"
        );
        let route = format!(
            "Task waggledance run run-7 reports back to the conversation that asked for it.\n\n\
             When you need the owner's input, run `waggledance mail send --to route --corr run-7 \
             --kind question` with the question on stdin.\n\
             When done, run `waggledance mail send --to route --corr run-7 --kind result` with \
             the body on stdin, carrying four parts: `Done:`, `Proof:`, `Left:`, `Where:`.\n\
             Never paste transcripts or secrets.\n\n{steer}"
        );
        for stored in [steer, wd.as_str(), route.as_str()] {
            assert!(is_steer(stored), "{stored}");
            assert_eq!(task_body(stored), steer);
            assert_eq!(with_hold_line(stored), stored);
        }
        assert_eq!(wd_corr(&wd), Some("t-1a2b3c"));
        assert_eq!(route_run_id(&route), Some("run-7"));
        let held = "fix it\n\nBefore ending a turn while work you handed out is still running, \
                    run `waggledance hold --why \"<what it waits for>\"`; when that work reports, \
                    mail your result or run `waggledance hold --release`.";
        assert_eq!(task_body(held), "fix it");
        assert!(is_answer(&wd_task("t-1", "Redo requested:\nmove it")));
        assert!(!is_answer(steer));
    }

    #[test]
    fn leaders_lookup_filters_by_both_labels_globally() {
        assert_eq!(
            leaders_args("proj-1"),
            vec![
                "ls",
                "-g",
                "--label",
                "waggledance.role=leader",
                "--label",
                "waggledance.project=proj-1",
                "--json"
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn logs_come_from_json_and_fall_back_to_text_when_json_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("paseo");
        let user = r#"{"type":"user_message","text":"do it\nquietly"}"#;
        for (json, want) in [
            (
                format!(r#"printf '%s' '{{"items":[{user}]}}'"#),
                "[User] do it\n[User]| quietly\n",
            ),
            (
                r#"printf '%s' '{"items":[{"type":"x","text":null}]}'"#.to_string(),
                "[User] plain\n",
            ),
            ("exit 2".to_string(), "[User] plain\n"),
        ] {
            let body = format!("case \"$*\" in *--json*) {json} ;; *) echo '[User] plain' ;; esac");
            script(&bin, &body);
            let cli = PaseoCli::with_binary(bin.to_str().unwrap());
            assert_eq!(cli.logs_since("a", "t").await.unwrap(), want, "{json}");
        }
    }

    #[tokio::test]
    async fn a_missing_binary_errors_naming_the_binary() {
        let err = PaseoCli::with_binary("/nonexistent/waggledance-test/paseo-missing")
            .workspaces()
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("/nonexistent/waggledance-test/paseo-missing"),
            "{err}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn cli_parses_stdout_only_and_names_unparsable_output() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("paseo");
        std::fs::write(
            &bin,
            concat!(
                "#!/bin/sh\n",
                "echo 'startup noise' >&2\n",
                "echo \"21:52:26.724 › [desktop] app startup { version: '0.11.2', platform: 'linux', arch: 'x64', isPackaged: true }\"\n",
                "echo \"21:52:26.731 › [linux-sandbox] { enabled: false, reason: 'requested by --no-sandbox' }\"\n",
                "case \"$1 $2\" in\n",
                "  inspect*) printf '{\"Status\":\"running\",\"Archived\":false,\"PendingPermissions\":[{}],\"UpdatedAt\":\"2026-10-14T14:04:56.399Z\"}' ;;\n",
                "  'workspace ls') printf '[{\"workspaceId\":\"wks_1\",\"isolation\":\"local\",\"cwd\":\"/x\"}]' ;;\n",
                "  'workspace create') echo wks_new ;;\n",
                "  'provider ls') printf '[{\"provider\":\"pi\",\"status\":\"available\",\"enabled\":\"Enabled\"}]' ;;\n",
                "  run*) printf '{\\n  \"agentId\": \"agent-9\",\\n  \"status\": \"completed\"\\n}\\n' ;;\n",
                "  wait*) printf '{\"agentId\":\"a\",\"status\":\"idle\",\"message\":\"Agent is idle.\"}' ;;\n",
                "  logs*) printf '[User] do it\\n12:00:00 done\\n' ;;\n",
                "  ls*) printf 'not json' ;;\n",
                "  send*) cat \"$4\" > \"$(dirname \"$0\")/sent\"; printf '{\"agentId\":\"a\",\"status\":\"permission\"}' ;;\n",
                "esac\n",
            ),
        )
        .unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cli = PaseoCli::with_binary(&bin.to_string_lossy());
        let mut state = cli.inspect("a").await;
        for _ in 0..50 {
            match &state {
                Err(PaseoError::Spawn { message, .. }) if message.contains("Text file busy") => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    state = cli.inspect("a").await;
                }
                _ => break,
            }
        }
        let state = state.unwrap();
        assert_eq!(
            state,
            AgentState {
                status: "running".into(),
                archived: false,
                pending_permissions: 1,
                permissions: vec![PendingPermission {
                    id: String::new(),
                    tool: String::new(),
                }],
                updated_at: Some("2026-10-14T14:04:56.399Z".into()),
                parent: None,
            }
        );
        assert_eq!(cli.workspaces().await.unwrap()[0].id, "wks_1");
        assert_eq!(cli.providers().await.unwrap(), vec!["pi"]);
        assert_eq!(
            cli.create_workspace(Path::new("/x")).await.unwrap(),
            "wks_new"
        );
        let turn = Duration::from_secs(5);
        assert_eq!(
            cli.run_and_wait(&spec("", "", "", "t"), turn)
                .await
                .unwrap(),
            ("agent-9".to_string(), TurnEnd::Completed)
        );
        assert_eq!(
            cli.wait("a", turn).await.unwrap(),
            TurnEnd::Other {
                status: "idle".into(),
                message: "Agent is idle.".into()
            }
        );
        assert_eq!(
            cli.logs_since("a", "2026-10-14T00:00:00Z").await.unwrap(),
            "[User] do it\n12:00:00 done\n"
        );
        cli.send("a", "hello $(not run)").await.unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("sent")).unwrap(),
            "hello $(not run)"
        );
        let err = cli.run_leaders("proj-1", "run-1").await.unwrap_err();
        assert!(matches!(err, PaseoError::Unparsable { .. }), "{err}");
        assert!(err.to_string().contains("ls"), "{err}");
    }

    #[test]
    fn binary_resolution_prefers_config_then_an_existing_paseo_cli_then_paseo() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("paseo-bundled");
        std::fs::write(&cli, "").unwrap();
        let bundled = || Some(cli.clone().into_os_string());
        assert_eq!(resolve_binary("/opt/paseo", bundled()), "/opt/paseo");
        assert_eq!(resolve_binary("", bundled()), cli.to_string_lossy());
        assert_eq!(
            resolve_binary("", Some(dir.path().join("gone").into_os_string())),
            "paseo"
        );
        assert_eq!(resolve_binary("", Some(OsString::new())), "paseo");
        assert_eq!(resolve_binary("", None), "paseo");
    }

    #[cfg(unix)]
    const LISTS: &str =
        "echo \"23:51:21.452 › [desktop] app startup { version: '0.11.2' }\"\nprintf '[]\\n'";

    #[cfg(unix)]
    fn script(path: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        for _ in 0..50 {
            match std::process::Command::new(path).arg("settle").output() {
                Err(e) if e.to_string().contains("Text file busy") => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => break,
            }
        }
        path.to_path_buf()
    }

    #[cfg(unix)]
    fn npm_cli(prefix: &Path, body: &str) -> PathBuf {
        let real = script(
            &prefix.join("lib/node_modules/@getpaseo/cli/bin/paseo"),
            body,
        );
        let link = prefix.join("bin/paseo");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(real, &link).unwrap();
        link
    }

    #[cfg(unix)]
    fn lossy(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn candidates_run_configured_npm_on_path_mise_newest_first_paseo_cli_then_paseo() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let on_path = npm_cli(&d.join("node"), LISTS);
        let mise = d.join("mise");
        let old = npm_cli(&mise.join("9.11.0"), LISTS);
        let new = npm_cli(&mise.join("24.19.0"), LISTS);
        let plain = script(&d.join("plain/paseo"), LISTS);
        let configured = script(&d.join("cfg/paseo"), LISTS);
        let wrapper = script(
            &d.join("wrapper/paseo"),
            "exec /opt/Paseo.AppImage --no-sandbox \"$@\"",
        );
        let bundled = script(&d.join("bundled/paseo"), LISTS);
        let path = std::env::join_paths([
            plain.parent().unwrap(),
            on_path.parent().unwrap(),
            new.parent().unwrap(),
        ])
        .unwrap();
        let cli = || Some(bundled.clone().into_os_string());

        let (got, notes) = candidates(
            &lossy(&configured),
            Some(path.clone()),
            Some(mise.clone()),
            cli(),
        );
        assert_eq!(
            got,
            vec![
                lossy(&configured),
                lossy(&on_path),
                lossy(&new),
                lossy(&old),
                lossy(&bundled),
                "paseo".to_string()
            ]
        );
        assert!(notes.is_empty(), "{notes:?}");

        let (got, notes) = candidates(
            &lossy(&wrapper),
            Some(path.clone()),
            Some(mise.clone()),
            cli(),
        );
        assert_eq!(
            got[..4],
            [lossy(&on_path), lossy(&new), lossy(&old), lossy(&wrapper)]
        );
        assert!(notes[0].contains("AppImage wrapper"), "{notes:?}");

        let alone = std::env::join_paths([plain.parent().unwrap()]).unwrap();
        let gone = Some(d.join("missing").into_os_string());
        let (got, notes) = candidates(&lossy(&wrapper), Some(alone), None, gone);
        assert_eq!(got, vec![lossy(&wrapper), "paseo".to_string()]);
        assert!(notes.is_empty(), "{notes:?}");

        let npm_first = std::env::join_paths([on_path.parent().unwrap()]).unwrap();
        let (got, _) = candidates("", Some(npm_first), None, None);
        assert_eq!(got, vec![lossy(&on_path)]);
    }

    #[cfg(unix)]
    #[test]
    fn the_npm_cli_beats_a_working_configured_wrapper_and_non_json_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let npm = npm_cli(&d.join("node"), LISTS);
        let wrapper = script(
            &d.join("wrapper/paseo"),
            &format!(": /home/u/Applications/Paseo.AppImage\n{LISTS}"),
        );
        let path = std::env::join_paths([npm.parent().unwrap()]).unwrap();
        let (c, notes) = candidates(&lossy(&wrapper), Some(path), None, None);
        let found = detect(&c, notes);
        assert_eq!(found.binary, Some(lossy(&npm)));
        assert!(found.rejected.is_empty(), "{found:?}");
        assert!(found.notes[0].contains(&lossy(&wrapper)), "{found:?}");

        let noisy = script(&d.join("noisy/paseo"), "echo 'not json'");
        let found = detect(&[lossy(&noisy), lossy(&npm)], Vec::new());
        assert_eq!(found.binary, Some(lossy(&npm)));
        assert_eq!(found.rejected.len(), 1);
        assert_eq!(found.rejected[0].0, lossy(&noisy));
        assert!(found.rejected[0].1.contains("no JSON"), "{found:?}");
    }

    #[cfg(unix)]
    #[test]
    fn with_no_working_cli_the_refusal_lists_every_candidate_and_why() {
        let dir = tempfile::tempdir().unwrap();
        let noisy = script(&dir.path().join("noisy/paseo"), "echo 'not json'");
        let failing = script(&dir.path().join("failing/paseo"), "exit 3");
        let missing = dir.path().join("missing/paseo");
        let found = detect(
            &[lossy(&noisy), lossy(&failing), lossy(&missing)],
            Vec::new(),
        );
        assert_eq!(found.binary, None);
        let why = found.unavailable();
        for (path, reason) in [
            (&noisy, "no JSON"),
            (&failing, "exited"),
            (&missing, "could not be started"),
        ] {
            assert!(why.contains(&format!("`{}` (", lossy(path))), "{why}");
            assert!(why.contains(reason), "{why}");
        }
        assert!(why.contains("@getpaseo/cli"), "{why}");
    }

    #[cfg(unix)]
    #[test]
    fn only_a_successful_detection_is_cached() {
        let dir = tempfile::tempdir().unwrap();
        let counted = script(
            &dir.path().join("counted/paseo"),
            &format!("[ \"$1\" = ls ] && echo x >> \"$(dirname \"$0\")/count\"\n{LISTS}"),
        );
        let key = vec![lossy(&counted)];
        assert_eq!(
            detect_cached(key.clone(), Vec::new()).binary,
            Some(key[0].clone())
        );
        assert_eq!(
            detect_cached(key.clone(), Vec::new()).binary,
            Some(key[0].clone())
        );
        let count = std::fs::read_to_string(dir.path().join("counted/count")).unwrap();
        assert_eq!(count.lines().count(), 1);

        let late = script(
            &dir.path().join("late/paseo"),
            &format!("[ -f \"$(dirname \"$0\")/ok\" ] || exit 1\n{LISTS}"),
        );
        let key = vec![lossy(&late)];
        assert_eq!(detect_cached(key.clone(), Vec::new()).binary, None);
        std::fs::write(dir.path().join("late/ok"), "").unwrap();
        assert_eq!(
            detect_cached(key.clone(), Vec::new()).binary,
            Some(key[0].clone())
        );
    }

    #[cfg(unix)]
    #[test]
    fn paseo_is_available_when_forced_on_or_a_cli_is_detected_and_off_when_forced_off() {
        let dir = tempfile::tempdir().unwrap();
        let working = script(&dir.path().join("cfg/paseo"), LISTS);
        let config = |enabled, binary: &Path| PaseoConfig {
            enabled,
            binary: lossy(binary),
            ..PaseoConfig::default()
        };
        let missing = dir.path().join("missing/paseo");
        assert!(paseo_available(&config(Some(true), &missing)));
        assert!(!paseo_available(&config(Some(false), &working)));
        assert!(paseo_unavailable(&config(Some(false), &working))
            .unwrap()
            .contains("`enabled = false`"));
        assert!(paseo_available(&config(None, &working)));
        assert_eq!(
            detect_binary(&config(None, &working)).binary,
            Some(lossy(&working))
        );
    }

    #[test]
    #[ignore]
    fn real_host_detects_a_paseo_cli() {
        let found = detect_binary(&PaseoConfig::default());
        println!("{found:?}");
        assert!(found.binary.is_some(), "{}", found.unavailable());
    }

    #[test]
    fn child_processes_drop_the_caller_agent_and_keep_paseo_home() {
        let cmd = command("paseo", &["ls".into()]);
        let envs: Vec<_> = cmd.as_std().get_envs().collect();
        for key in ["PASEO_AGENT_ID", "PASEO_AGENT_CWD"] {
            assert!(
                envs.contains(&(std::ffi::OsStr::new(key), None)),
                "{envs:?}"
            );
        }
        assert!(!envs.iter().any(|(k, _)| *k == "PASEO_HOME"), "{envs:?}");
        assert_eq!(envs.len(), 2, "{envs:?}");
    }

    #[tokio::test]
    async fn the_fake_scripts_turn_ends_statuses_and_permissions_and_records_calls() {
        let fake = FakePaseo::default();
        fake.add_leader("a", "idle", false);
        fake.push_turn_end(TurnEnd::Permission);
        fake.push_turn_end(TurnEnd::Completed);
        fake.set_status("a", "running");
        fake.set_permissions("a", &["Write"]);
        let turn = Duration::from_secs(1);
        let state = fake.inspect("a").await.unwrap();
        assert_eq!(state.status, "running");
        assert_eq!(state.pending_permissions, 1);
        assert_eq!(state.permissions[0].tool, "Write");
        assert_eq!(fake.wait("a", turn).await.unwrap(), TurnEnd::Permission);
        assert_eq!(fake.wait("a", turn).await.unwrap(), TurnEnd::Completed);
        assert_eq!(
            fake.calls(),
            vec![
                Call::Inspect("a".into()),
                Call::Wait("a".into()),
                Call::Wait("a".into()),
            ]
        );
    }

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../testdata/fixtures/paseo-0.11.2/", $name))
        };
    }

    #[test]
    fn blocking_run_and_send_fixtures_end_their_turn_completed() {
        assert_eq!(
            parse_turn_end(fixture!("run-blocking-cli.out")).unwrap(),
            (
                "9950faad-b964-46a9-ac31-121939d43222".to_string(),
                TurnEnd::Completed
            )
        );
        for out in [
            fixture!("send-blocking.out"),
            fixture!("send-while-busy.out"),
        ] {
            assert_eq!(parse_turn_end(out).unwrap().1, TurnEnd::Completed);
        }
        assert_eq!(
            parse_turn_end(fixture!("send-perm.out")).unwrap().1,
            TurnEnd::Permission
        );
        assert_eq!(
            parse_turn_end(fixture!("send-nowait.out")).unwrap().1,
            TurnEnd::Other {
                status: "sent".into(),
                message: "Message sent, not waiting for completion".into()
            }
        );
        assert!(parse_turn_end(fixture!("send-killed.out")).is_err());
    }

    #[test]
    fn wait_fixture_reports_idle_with_the_last_activity() {
        match parse_turn_end(fixture!("wait.out")).unwrap().1 {
            TurnEnd::Other { status, message } => {
                assert_eq!(status, "idle");
                assert!(message.starts_with("Agent is idle.\n"), "{message}");
            }
            other => panic!("expected Other, got {other:?}"),
        }
    }

    #[test]
    fn the_after_permission_wait_ends_at_the_turn_not_the_allow() {
        let allowed = parse_inspect(fixture!("inspect-after-allow.out")).unwrap();
        assert_eq!(allowed.status, "running");
        assert_eq!(allowed.pending_permissions, 0);
        assert!(allowed.permissions.is_empty());
        match parse_turn_end(fixture!("wait-after-allow.out")).unwrap().1 {
            TurnEnd::Other { status, message } => {
                assert_eq!(status, "idle");
                assert!(message.contains("PERM-DONE"), "{message}");
            }
            other => panic!("expected Other, got {other:?}"),
        }
        assert_eq!(
            parse_turn_end(fixture!("wait-second-permission.out"))
                .unwrap()
                .1,
            TurnEnd::Permission
        );
    }

    #[test]
    fn inspect_fixtures_name_status_and_pending_permissions() {
        let pending = parse_inspect(fixture!("inspect-pending.out")).unwrap();
        assert_eq!(pending.status, "running");
        assert_eq!(pending.pending_permissions, 1);
        assert_eq!(
            pending.permissions,
            vec![PendingPermission {
                id: "permission-048112ac-89df-4631-ae6e-f0509a0980a1".into(),
                tool: "Write".into(),
            }]
        );
        let running = parse_inspect(fixture!("inspect-running.out")).unwrap();
        assert_eq!(running.status, "running");
        assert!(running.permissions.is_empty());
        let permits: Vec<serde_json::Value> = parse_document(fixture!("permit-ls.out")).unwrap();
        assert_eq!(permits.len(), 1);
        assert_eq!(permits[0]["name"], "Write");
    }

    #[test]
    fn the_inside_agent_wrapper_prints_only_noise_including_multi_line_objects() {
        let out = fixture!("run-blocking.out");
        assert_eq!(strip_noise(out), "");
        assert!(parse_turn_end(out).is_err());
        assert_eq!(last_id(out), None);
        let followed = format!("{out}{}", fixture!("send-blocking.out"));
        assert_eq!(parse_turn_end(&followed).unwrap().1, TurnEnd::Completed);
        assert_eq!(last_id(&format!("{out}wks_9\n")).as_deref(), Some("wks_9"));
    }

    #[test]
    fn the_systemd_wrapper_lists_agents_after_its_noise_lines() {
        let ids = parse_leaders(fixture!("wrapper-systemd-ls.out")).unwrap();
        assert_eq!(ids.len(), 5);
        assert_eq!(ids[0], "35eca12c-e112-4690-bf48-af0222f659e1");
        assert!(strip_noise(fixture!("wrapper-systemd-ls.out")).starts_with('['));
        assert!(parse_leaders(fixture!("wrapper-systemd-ls.err")).is_err());
    }

    #[test]
    fn parse_listed_keeps_cwd_status_and_created_and_reads_the_empty_label_list() {
        let agents = parse_listed(fixture!("wrapper-systemd-ls.out")).unwrap();
        assert_eq!(agents.len(), 5);
        assert_eq!(agents[0].id, "35eca12c-e112-4690-bf48-af0222f659e1");
        assert_eq!(agents[0].cwd, "~/Projects/goglbe/waggledance");
        assert_eq!(agents[0].status, "running");
        assert_eq!(agents[0].created.as_deref(), Some("1 hours ago"));
        let labelled = fixture!("ls-label-leader.out");
        assert!(
            labelled.lines().count() > 1,
            "the capture keeps its noise lines"
        );
        assert!(parse_listed(labelled).unwrap().is_empty());
        let sparse = parse_listed(r#"[{"id": "a"}]"#).unwrap();
        assert_eq!(
            (sparse[0].cwd.as_str(), sparse[0].status.as_str()),
            ("", "")
        );
        assert_eq!(sparse[0].created, None);
    }

    #[test]
    fn leaders_lists_filter_by_role() {
        assert_eq!(
            role_leaders_args(),
            ["ls", "-g", "--label", "waggledance.role=leader", "--json"]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn all_leaders_lists_every_role_leader_across_projects() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv");
        let bin = script(
            &dir.path().join("paseo"),
            &format!(
                "echo \"$*\" >> '{}'\nprintf '[{{\"id\":\"lead-a\"}},{{\"id\":\"lead-b\"}}]'",
                argv.display()
            ),
        );
        let cli = PaseoCli::with_binary(&lossy(&bin));
        assert_eq!(
            cli.all_leaders().await.unwrap(),
            vec!["lead-a".to_string(), "lead-b".to_string()]
        );
        let lines: Vec<String> = std::fs::read_to_string(&argv)
            .unwrap()
            .lines()
            .filter(|l| *l != "settle")
            .map(str::to_string)
            .collect();
        assert_eq!(lines, ["ls -g --label waggledance.role=leader --json"]);
    }

    #[test]
    fn paseo_created_ages_order_older_agents_larger() {
        assert_eq!(created_age_secs("1 hours ago"), Some(3_600));
        assert_eq!(created_age_secs("36 minutes ago"), Some(2_160));
        assert_eq!(created_age_secs("2 days ago"), Some(172_800));
        assert_eq!(created_age_secs("just now"), Some(0));
        assert_eq!(created_age_secs("2026-10-17T10:00:00Z"), None);
    }

    #[test]
    fn the_npm_cli_fixtures_parse_past_their_leading_line() {
        assert_eq!(
            parse_turn_end(fixture!("npm-run-blocking.out")).unwrap(),
            (
                "e7baf63c-e456-4359-b56e-6f4a19faab8c".to_string(),
                TurnEnd::Permission
            )
        );
        let workspaces: Vec<Workspace> = parse_document(fixture!("npm-workspace-ls.out")).unwrap();
        assert_eq!(workspaces[0].id, "wks_02145c30b3744429");
        assert!(workspaces.iter().all(|w| w.isolation == "local"));
    }

    #[test]
    fn provider_ls_keeps_available_enabled_providers_in_listed_order() {
        assert_eq!(
            parse_providers(fixture!("npm-provider-ls.out")).unwrap(),
            vec!["claude", "codex", "pi", "antigravity"]
        );
    }

    #[test]
    fn a_json_error_object_names_its_code_and_message() {
        assert_eq!(
            reported_error(fixture!("npm-run-missing-provider.err")),
            Some(("MISSING_PROVIDER".into(), "Provider is required".into()))
        );
        for out in [
            fixture!("npm-run-blocking.out"),
            fixture!("npm-provider-ls.out"),
            fixture!("inspect-running.out"),
            fixture!("wrapper-systemd-ls.err"),
            fixture!("run-blocking.out"),
        ] {
            assert_eq!(reported_error(out), None);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failing_command_surfaces_the_paseo_error_instead_of_its_exit_status() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("testdata/fixtures/paseo-0.11.2/npm-run-missing-provider.err");
        let bin = script(
            &dir.path().join("paseo"),
            &format!("cat '{}' >&2\nexit 1", fixture.display()),
        );
        let err = PaseoCli::with_binary(&lossy(&bin))
            .run_and_wait(&spec("", "", "", "t"), Duration::from_secs(5))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("MISSING_PROVIDER"), "{err}");
        assert!(err.contains("Provider is required"), "{err}");
        assert!(!err.contains("exit status"), "{err}");
    }

    #[test]
    fn logs_fixtures_keep_every_line_and_show_the_interrupted_turn() {
        let busy = fixture!("logs-after-busy.out");
        assert_eq!(strip_noise(busy), busy);
        assert!(busy.lines().any(|l| l == "SHORT-DONE"));
        assert!(!busy.lines().any(|l| l == "LONG-DONE"));
        let killed = fixture!("logs-after-kill.out");
        assert_eq!(strip_noise(killed), killed);
        assert!(killed
            .lines()
            .last()
            .unwrap()
            .starts_with("[Task notification]"));
    }

    #[tokio::test]
    #[ignore]
    async fn real_paseo_cli_lists_workspaces_and_leaders() {
        let cli = PaseoCli::new(&PaseoConfig::default());
        let workspaces = cli.workspaces().await.unwrap();
        let leaders = cli
            .run_leaders("waggledance-probe-no-such-project", "no-such-run")
            .await
            .unwrap();
        println!("workspaces: {workspaces:?}");
        println!("leaders: {leaders:?}");
        assert!(leaders.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn archive_and_permit_run_their_cli_verbs_on_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv");
        let bin = script(
            &dir.path().join("paseo"),
            &format!("echo \"$*\" >> '{}'\nprintf '{{}}'", argv.display()),
        );
        let cli = PaseoCli::with_binary(&lossy(&bin));
        cli.archive("lead-1").await.unwrap();
        cli.permit("lead-1", "req-7", true).await.unwrap();
        cli.permit("lead-1", "req-8", false).await.unwrap();
        cli.set_mode("lead-1", "bypassPermissions").await.unwrap();
        let lines: Vec<String> = std::fs::read_to_string(&argv)
            .unwrap()
            .lines()
            .filter(|l| *l != "settle")
            .map(str::to_string)
            .collect();
        assert_eq!(
            lines,
            [
                "archive lead-1 --json",
                "permit allow lead-1 req-7 --json",
                "permit deny lead-1 req-8 --json",
                "agent mode lead-1 bypassPermissions --json",
            ]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn permits_reads_the_permit_ls_rows() {
        let dir = tempfile::tempdir().unwrap();
        let bin = script(
            &dir.path().join("paseo"),
            r#"printf '[{"id":"req-1","agentId":"lead-1","name":"Bash","description":"ls -la","provider":"claude"}]'"#,
        );
        let cli = PaseoCli::with_binary(&lossy(&bin));
        assert_eq!(
            cli.permits().await.unwrap(),
            vec![Permit {
                id: "req-1".into(),
                agent_id: "lead-1".into(),
                name: "Bash".into(),
                description: "ls -la".into(),
            }]
        );
    }

    #[tokio::test]
    async fn the_leader_mode_defaults_to_bypass_a_file_mode_wins_and_an_empty_global_passes_no_flag(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let fake = FakePaseo::default();
        fake.add_workspace("wks_root", "local", dir.path());
        let argv = |config: &PaseoConfig, settings: &ProjectPaseo| {
            let fake = &fake;
            let root = dir.path().to_path_buf();
            let (config, settings) = (config.clone(), settings.clone());
            async move {
                let s = resolve_leader(fake, &config, &settings, &project(&root), "run-1", false)
                    .await
                    .unwrap();
                run_args(&s.spec("t", Vec::new()))
            }
        };
        let pair = |args: &[String], value: &str| {
            args.windows(2).any(|w| w[0] == "--mode" && w[1] == value)
        };
        let none = ProjectPaseo::default();
        let args = argv(&PaseoConfig::default(), &none).await;
        assert!(pair(&args, "bypassPermissions"), "{args:?}");
        let file = ProjectPaseo {
            mode: Some("acceptEdits".into()),
            ..ProjectPaseo::default()
        };
        assert!(pair(
            &argv(&PaseoConfig::default(), &file).await,
            "acceptEdits"
        ));
        let empty = PaseoConfig {
            mode: String::new(),
            ..PaseoConfig::default()
        };
        assert_eq!(leader_mode(&empty, &none, "p-1"), "");
        let args = argv(&empty, &none).await;
        assert!(!args.iter().any(|a| a == "--mode"), "{args:?}");
    }

    #[test]
    fn pilot_projects_get_the_safe_mode_and_everyone_else_keeps_the_global_mode() {
        let config = PaseoConfig {
            safe_mode_pilot: vec!["pilot".into()],
            ..PaseoConfig::default()
        };
        let none = ProjectPaseo::default();
        assert_eq!(leader_mode(&config, &none, "pilot"), "default");
        assert_eq!(leader_mode(&config, &none, "other"), "bypassPermissions");
        let explicit = ProjectPaseo {
            mode: Some("bypassPermissions".into()),
            ..ProjectPaseo::default()
        };
        assert_eq!(
            leader_mode(&config, &explicit, "pilot"),
            "bypassPermissions"
        );
        let blank = ProjectPaseo {
            mode: Some(String::new()),
            ..ProjectPaseo::default()
        };
        assert_eq!(leader_mode(&config, &blank, "pilot"), "default");
        let custom = PaseoConfig {
            safe_mode: "acceptEdits".into(),
            ..config
        };
        assert_eq!(leader_mode(&custom, &none, "pilot"), "acceptEdits");
    }

    #[tokio::test]
    async fn a_config_without_safe_mode_pilot_keeps_every_project_on_bypass() {
        let config: waggledance_core::Config =
            toml::from_str("[paseo]\nenabled = true\nsafe_mode = \"acceptEdits\"\n").unwrap();
        assert!(config.paseo.safe_mode_pilot.is_empty());
        let none = ProjectPaseo::default();
        for id in ["proj-1", "proj-2", "default", "acceptEdits", ""] {
            assert_eq!(
                leader_mode(&config.paseo, &none, id),
                "bypassPermissions",
                "{id}"
            );
        }
        let fake = FakePaseo::default();
        let dir = tempfile::tempdir().unwrap();
        fake.add_workspace("wks_root", "local", dir.path());
        let spec = resolve_leader(
            &fake,
            &config.paseo,
            &none,
            &project(dir.path()),
            "run-1",
            false,
        )
        .await
        .unwrap();
        assert_eq!(spec.mode, "bypassPermissions");
    }

    #[test]
    fn a_mode_outside_allowed_modes_is_refused_naming_the_list_and_never_upgraded() {
        let open = ProjectPermissions::default();
        assert!(check_mode_allowed("bypassPermissions", &open).is_ok());
        let tight = ProjectPermissions {
            allowed_modes: vec!["default".into(), "acceptEdits".into()],
            env_allow: Vec::new(),
        };
        assert!(check_mode_allowed("default", &tight).is_ok());
        assert!(check_mode_allowed("", &tight).is_ok());
        let err = check_mode_allowed("bypassPermissions", &tight).unwrap_err();
        assert!(err.contains("bypassPermissions"), "{err}");
        assert!(err.contains("[default, acceptEdits]"), "{err}");
    }

    #[test]
    fn env_allow_keeps_only_the_named_variables_and_an_empty_list_filters_nothing() {
        let env = leader_env("run-1", Some("t-abc:2"));
        let open = ProjectPermissions::default();
        assert_eq!(filter_env(env.clone(), &open), env);
        let tight = ProjectPermissions {
            allowed_modes: Vec::new(),
            env_allow: vec!["WAGGLEDANCE_RUN_ID".into()],
        };
        assert_eq!(filter_env(env, &tight), ["WAGGLEDANCE_RUN_ID=run-1"]);
    }

    #[test]
    fn filter_env_always_drops_waggledance_home_even_when_env_allow_lists_it() {
        let mut env = leader_env("run-1", None);
        env.push("WAGGLEDANCE_HOME=/elsewhere".into());
        let open = ProjectPermissions::default();
        assert!(!filter_env(env.clone(), &open)
            .iter()
            .any(|e| e.starts_with("WAGGLEDANCE_HOME=")));
        let listed = ProjectPermissions {
            allowed_modes: Vec::new(),
            env_allow: vec!["WAGGLEDANCE_HOME".into(), "WAGGLEDANCE_RUN_ID".into()],
        };
        assert_eq!(filter_env(env, &listed), ["WAGGLEDANCE_RUN_ID=run-1"]);
    }

    fn set_modes(fake: &FakePaseo) -> Vec<(String, String)> {
        fake.calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::SetMode(id, mode) => Some((id, mode)),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn ensure_mode_skips_matches_repairs_once_and_reports_a_mode_that_stays_wrong() {
        let (settle, poll) = (Duration::from_millis(20), Duration::from_millis(1));
        let bypass = "bypassPermissions";
        let fake = FakePaseo::default();
        assert_eq!(
            ensure_mode(&fake, "x", "", settle, poll).await,
            ModeCheck::Skipped
        );
        assert!(fake.calls().is_empty());

        fake.add_leader("ok", "idle", false);
        assert_eq!(
            ensure_mode(&fake, "ok", bypass, settle, poll).await,
            ModeCheck::Matched
        );
        fake.script_modes(
            "late",
            &[Some("default"), Some("default"), Some(bypass)],
            false,
        );
        assert_eq!(
            ensure_mode(&fake, "late", bypass, Duration::from_secs(5), poll).await,
            ModeCheck::Matched
        );
        assert!(set_modes(&fake).is_empty());

        fake.script_modes("fixable", &[Some("default")], false);
        assert_eq!(
            ensure_mode(&fake, "fixable", bypass, settle, poll).await,
            ModeCheck::Repaired
        );
        assert_eq!(set_modes(&fake), [("fixable".into(), bypass.into())]);

        let fake = FakePaseo::default();
        fake.script_modes("stuck", &[Some("default")], true);
        assert_eq!(
            ensure_mode(&fake, "stuck", bypass, settle, poll).await,
            ModeCheck::Mismatch {
                runtime: Some("default".into())
            }
        );
        fake.state.lock().unwrap().stuck.insert("gone".into());
        assert_eq!(
            ensure_mode(&fake, "gone", bypass, settle, poll).await,
            ModeCheck::Mismatch { runtime: None }
        );
        assert_eq!(
            set_modes(&fake),
            [
                ("stuck".to_string(), bypass.to_string()),
                ("gone".to_string(), bypass.to_string())
            ]
        );
    }

    #[test]
    fn the_runtime_mode_is_runtime_info_mode_id_in_the_agent_record_under_paseo_home() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("agents").join("home-u-proj");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ff24c29b.json"),
            r#"{"id":"ff24c29b","currentModeId":"bypassPermissions","runtimeInfo":{"provider":"claude","modeId":"default"}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("bare.json"), r#"{"id":"bare"}"#).unwrap();
        assert_eq!(
            record_mode(home.path(), "ff24c29b").as_deref(),
            Some("default")
        );
        assert_eq!(record_mode(home.path(), "bare"), None);
        assert_eq!(record_mode(home.path(), "missing"), None);
        assert_eq!(
            record_mode(home.path(), "../agents/home-u-proj/ff24c29b"),
            None
        );
        assert_eq!(record_mode(Path::new("/nonexistent"), "ff24c29b"), None);
        assert_eq!(
            paseo_home(Some("/srv/ph".into())),
            Some(PathBuf::from("/srv/ph"))
        );
    }

    #[test]
    fn inspect_reads_the_parent_agent_id() {
        let child = parse_inspect(r#"{"Status":"running","ParentAgentId":"lead-1"}"#).unwrap();
        assert_eq!(child.parent.as_deref(), Some("lead-1"));
        let root = parse_inspect(r#"{"Status":"idle","ParentAgentId":null}"#).unwrap();
        assert_eq!(root.parent, None);
    }
}

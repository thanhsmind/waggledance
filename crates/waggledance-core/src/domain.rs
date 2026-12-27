//! Domain types. Pure data — no dependency on Axum/Tauri/SQLite.

use crate::config::ReplyRouteConfig;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::path::PathBuf;

/// A registered project: a root directory the supervisor works in.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub root_path: PathBuf,
    /// RFC3339 timestamps.
    pub created_at: String,
    pub last_seen_at: String,
    /// D6 opt-in: true only when this project has been switched into
    /// orchestrator-dispatch mode. Effective only when `terminal.enabled` is
    /// also on (the caller combines the two — see `Engine::orchestration_allowed`).
    pub orchestration_enabled: bool,
}

/// One orchestrator dispatch: a task sent to one pane, from baseline capture
/// to a terminal status. Durable per D7 so a restarted orchestrator recovers
/// the fleet by reading run state instead of carrying a prompt-side roster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub project_id: String,
    pub pane_id: String,
    /// The preset used to spawn the pane, or `None` when `dispatch` targeted
    /// an already-running pane instead of spawning one (D3).
    pub preset_label: Option<String>,
    pub task: String,
    /// Pre-send transcript capture the run's delta and marker-freshness are
    /// measured against (D5).
    pub baseline: String,
    /// The split completion token minted for this run (D5).
    pub marker: String,
    /// Protocol status enum string: pending/working/done/blocked/failed/timeout.
    pub status: String,
    // The bee feature a run was started for (board-run-actions D3) lives on
    // the `runs.feature` COLUMN, not on this struct: it is written by
    // `SqliteStore::insert_run`'s own `feature` argument and read back by
    // `list_live_runs_for_feature` / `run_feature`. It is not a field here
    // yet only because this struct is built by literal in six files across
    // both crates, none of which the board cells could reserve; folding it in
    // is a mechanical follow-up, and every caller that needs the value
    // already has a store method for it. bra-3 added the second such caller:
    // `server.rs::project_live_board_runs`, which filters to the `working`
    // rows first so the side read only ever touches a handful of them.
    /// RFC3339 timestamps.
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunResultRow {
    pub run_id: Option<String>,
    pub request_id: Option<String>,
    pub project_id: String,
    pub schema: Option<String>,
    pub digest: String,
    pub raw: String,
    pub verification: String,
    pub reasons: String,
    pub bee_claim: Option<String>,
    pub received_at: String,
    pub late: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunDependency {
    pub run_id: String,
    pub status: Option<String>,
    pub verification: Option<String>,
    pub settled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DependencyGate {
    Ready,
    Waiting,
    Blocked(String),
}

pub fn dependency_gate(deps: &[RunDependency]) -> DependencyGate {
    for dep in deps {
        let reason = match (dep.status.as_deref(), dep.verification.as_deref()) {
            (None, _) => Some("no longer exists".to_string()),
            (Some(status @ ("lost" | "dismissed" | "timeout")), _) => {
                Some(format!("ended {status}"))
            }
            (_, Some("rejected")) => Some("was rejected".to_string()),
            _ => None,
        };
        if let Some(reason) = reason {
            return DependencyGate::Blocked(format!("dependency {} {reason}", dep.run_id));
        }
    }
    if deps.iter().all(|d| match d.verification.as_deref() {
        Some(verification) => verification == "verified",
        None => d.status.as_deref() == Some("done") && d.settled,
    }) {
        DependencyGate::Ready
    } else {
        DependencyGate::Waiting
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalTask {
    pub project_id: String,
    pub task_id: String,
    pub run_id: Option<String>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalArtifact {
    pub kind: String,
    pub subject: String,
    pub project_id: Option<String>,
    pub reference: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub tasks: Vec<GoalTask>,
    pub required_artifacts: Vec<String>,
    pub artifacts: Vec<GoalArtifact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAcceptance {
    pub run_id: String,
    pub state: String,
    pub actor: String,
    pub at: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunExpectation {
    pub expected_revision: Option<String>,
    pub criteria: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct LeaderRun {
    pub run: Run,
    pub request_id: Option<String>,
    pub follow_up_of: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RunRecord {
    pub run: Run,
    pub request_id: Option<String>,
    pub caller: Option<String>,
    pub follow_up_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnansweredQuestion {
    pub seq: i64,
    pub corr: String,
    pub project_id: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderRuntime {
    pub provider: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
}

impl LeaderRuntime {
    pub fn is_empty(&self) -> bool {
        self.provider.is_none() && self.mode.is_none() && self.thinking.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxMessage {
    pub seq: i64,
    pub recipient: String,
    pub corr: String,
    pub project_id: String,
    pub kind: String,
    pub body: String,
    pub created_at: String,
    pub acked_at: Option<String>,
    pub attempts: i64,
    pub dead_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskOrigin {
    Telegram,
    Board,
    Cron,
    Session,
}

impl TaskOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskOrigin::Telegram => "telegram",
            TaskOrigin::Board => "board",
            TaskOrigin::Cron => "cron",
            TaskOrigin::Session => "session",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "telegram" => Ok(TaskOrigin::Telegram),
            "board" => Ok(TaskOrigin::Board),
            "cron" => Ok(TaskOrigin::Cron),
            "session" => Ok(TaskOrigin::Session),
            other => Err(format!(
                "unknown origin `{other}`: use telegram, board, cron or session"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WdTask {
    pub corr: String,
    pub project_id: String,
    pub leader_id: Option<String>,
    pub state: String,
    pub created_at: String,
    pub last_delivered_at: Option<String>,
    pub last_mail_at: Option<String>,
    pub nudged_at: Option<String>,
    pub progress_sent_at: Option<String>,
    pub changed_at: String,
    pub board_sent_at: Option<String>,
    pub origin: Option<TaskOrigin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub req_id: String,
    pub corr: String,
    pub leader_id: String,
    pub tool: String,
    pub description: String,
    pub seen_at: String,
    pub answered_at: Option<String>,
    pub closed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaderHold {
    pub leader_id: String,
    pub why: String,
    pub set_at: String,
    pub until: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpkeepTick {
    pub project_id: String,
    pub ticked_at: String,
    pub outcome: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpkeepDispatch {
    pub project_id: String,
    pub kind: String,
    pub request_id: String,
    pub run_id: String,
    pub dispatched_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RouteId(String);

impl RouteId {
    pub fn parse(value: &str) -> Result<Self, String> {
        if value.is_empty()
            || value.len() > 64
            || !value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        {
            return Err(format!(
                "invalid route id `{value}`: must match ^[a-z0-9_-]{{1,64}}$"
            ));
        }
        Ok(Self(value.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RouteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyKind {
    NeedsInput,
    ApprovalRequired,
    Completed,
}

impl ReplyKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ReplyKind::NeedsInput => "needs_input",
            ReplyKind::ApprovalRequired => "approval_required",
            ReplyKind::Completed => "completed",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "needs_input" => Ok(ReplyKind::NeedsInput),
            "approval_required" => Ok(ReplyKind::ApprovalRequired),
            "completed" => Ok(ReplyKind::Completed),
            other => Err(format!(
                "unknown reply kind `{other}`: use needs_input, approval_required or completed"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Pending,
    Delivered,
    Dead,
    RouteError,
}

impl DeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            DeliveryState::Pending => "pending",
            DeliveryState::Delivered => "delivered",
            DeliveryState::Dead => "dead",
            DeliveryState::RouteError => "route_error",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "pending" => Ok(DeliveryState::Pending),
            "delivered" => Ok(DeliveryState::Delivered),
            "dead" => Ok(DeliveryState::Dead),
            "route_error" => Ok(DeliveryState::RouteError),
            other => Err(format!(
                "unknown delivery state `{other}`: use pending, delivered, dead or route_error"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyEvent {
    pub event_id: String,
    pub route_id: String,
    pub project_id: String,
    pub run_id: String,
    pub kind: ReplyKind,
    pub status: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyDelivery {
    pub event: ReplyEvent,
    pub state: DeliveryState,
    pub attempts: i64,
    pub next_at: String,
    pub last_error: Option<String>,
    pub delivered_at: Option<String>,
}

fn sha256_hex(input: &[u8]) -> String {
    let digest = Sha256::digest(input);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn route_for_token(routes: &[ReplyRouteConfig], token: &str) -> Result<RouteId, String> {
    if token.is_empty() {
        return Err("route token is empty".to_string());
    }
    let token_hash = sha256_hex(token.as_bytes());
    let mut matched: Option<&str> = None;
    for route in routes {
        let expected = route.token_sha256.to_ascii_lowercase();
        if constant_time_eq(token_hash.as_bytes(), expected.as_bytes()) && matched.is_none() {
            matched = Some(route.id.as_str());
        }
    }
    match matched {
        Some(id) => RouteId::parse(id),
        None => Err("unknown route token".to_string()),
    }
}

pub fn reply_event_id(run_id: &str, kind: ReplyKind, discriminator: Option<&str>) -> String {
    match kind {
        ReplyKind::Completed => format!("{run_id}:completed"),
        ReplyKind::NeedsInput => {
            let hash = sha256_hex(discriminator.unwrap_or("").as_bytes());
            format!("{run_id}:needs_input:{}", &hash[..16])
        }
        ReplyKind::ApprovalRequired => {
            format!("{run_id}:approval_required:{}", discriminator.unwrap_or(""))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(id: &str, token: &str) -> ReplyRouteConfig {
        ReplyRouteConfig {
            id: id.to_string(),
            token_sha256: sha256_hex(token.as_bytes()),
            command: vec!["/bin/true".to_string()],
        }
    }

    #[test]
    fn route_for_token_picks_matching_route_and_never_echoes_token() {
        let routes = vec![route("dot-a", "secret-a"), route("dot-b", "secret-b")];
        assert_eq!(
            route_for_token(&routes, "secret-a").unwrap().as_str(),
            "dot-a"
        );
        assert_eq!(
            route_for_token(&routes, "secret-b").unwrap().as_str(),
            "dot-b"
        );
        let bad = "super-secret-wrong-token";
        let err = route_for_token(&routes, bad).unwrap_err();
        assert!(!err.contains(bad));
        let empty_err = route_for_token(&routes, "").unwrap_err();
        assert!(!empty_err.is_empty());
    }

    #[test]
    fn route_id_and_reply_event_id_follow_contract() {
        assert!(RouteId::parse("dot-a_1").is_ok());
        assert!(RouteId::parse("").is_err());
        assert!(RouteId::parse("Dot-A").is_err());
        assert!(RouteId::parse(&"a".repeat(65)).is_err());

        assert_eq!(
            reply_event_id("run-1", ReplyKind::Completed, Some("ignored")),
            "run-1:completed"
        );
        let nid = reply_event_id("run-1", ReplyKind::NeedsInput, Some("question?"));
        assert!(nid.starts_with("run-1:needs_input:"));
        assert_eq!(nid.len(), "run-1:needs_input:".len() + 16);
        assert_eq!(
            reply_event_id(
                "run-1",
                ReplyKind::ApprovalRequired,
                Some("2026-01-01T00:00:00Z")
            ),
            "run-1:approval_required:2026-01-01T00:00:00Z"
        );
    }

    #[test]
    fn a_token_matching_route_b_never_yields_route_a_in_any_order() {
        let a = route("dot-a", "secret-a");
        let b = route("dot-b", "secret-b");
        for routes in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
            assert_eq!(
                route_for_token(&routes, "secret-b").unwrap().as_str(),
                "dot-b"
            );
            assert_eq!(
                route_for_token(&routes, "secret-a").unwrap().as_str(),
                "dot-a"
            );
        }
        assert!(route_for_token(std::slice::from_ref(&a), "secret-b").is_err());
        let mut near = a.clone();
        near.token_sha256 = b.token_sha256.clone();
        near.token_sha256.pop();
        near.token_sha256.push('x');
        assert!(route_for_token(&[near], "secret-b").is_err());
    }

    #[test]
    fn uppercase_token_sha256_in_config_still_matches() {
        let mut upper = route("dot-a", "secret-a");
        upper.token_sha256 = upper.token_sha256.to_ascii_uppercase();
        assert!(upper.token_sha256.bytes().any(|b| b.is_ascii_uppercase()));
        let other = route("dot-b", "secret-b");
        let routes = vec![other, upper];
        assert_eq!(
            route_for_token(&routes, "secret-a").unwrap().as_str(),
            "dot-a"
        );
        assert!(route_for_token(&routes, "SECRET-A").is_err());
    }
}

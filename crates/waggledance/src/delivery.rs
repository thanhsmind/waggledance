use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::Instant;
use waggledance_core::agent_usage::{self, AgentHomes};
use waggledance_core::config::{ActiveLoad, Cap, LimitsConfig, RoutingConfig, Spend};
use waggledance_core::domain::{
    dependency_gate, reply_event_id, DependencyGate, ReplyEvent, ReplyKind, Run,
};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::notify_store::NotifyStore;
use waggledance_core::repository::{Requeue, StatusWrite};
use waggledance_core::Engine;

use crate::continuation::{self, Continuation};
use crate::discovery::{self, Bounds};
use crate::orchestrate::{self, PASEO_PANE_PREFIX};
use crate::paseo::{self, ModeCheck, Paseo, PaseoError, TurnEnd};
use crate::reconcile::SILENT_AFTER;
use crate::routing;
use crate::takeover;

pub const TICK: Duration = Duration::from_secs(2);
const NOTICE_WINDOW: Duration = Duration::from_secs(3600);
const NOTICE_GAP: Duration = Duration::from_secs(30);
const MAY_STILL_FINISH: &str = "the leader may still be finishing";
const UNKNOWN_DELIVERY: &str =
    "it was being sent when the daemon stopped and no open leader carries \
                                it, so nobody can tell whether a leader received it";
const NO_REPLY: &str = "[waggledance] the leader ended its turn but left no reply to this task in its log — read its Paseo chat";
const LEADER_RUNNING: [&str; 2] = ["running", "initializing"];
const UNFINISHED: &str = "timeout";
const UNREAD_LIMIT: u32 = 3;
const LATE_REPLY: &str = "[waggledance] late reply";
const PASEO_RETRY: Duration = Duration::from_secs(10);

pub type NotifySlot = Arc<Mutex<Option<Arc<NotifyStore>>>>;

#[derive(Clone)]
pub struct Delivery {
    paseo: Arc<dyn Paseo>,
    engine: Arc<Engine>,
    data_dir: PathBuf,
    notify: NotifySlot,
    state: Arc<Mutex<State>>,
    backoff: [Duration; 4],
    permission_poll: Duration,
    mode_settle: Duration,
    mode_poll: Duration,
    paseo_retry: Duration,
    bounds: Bounds,
    homes: AgentHomes,
}

#[derive(Default)]
struct State {
    recovered: bool,
    discovering: bool,
    sweeping: bool,
    headers: HashMap<String, String>,
    inflight: HashSet<String>,
    not_before: HashMap<String, Instant>,
    quiet_until: HashMap<String, Instant>,
    held: HashMap<String, Cap>,
    budget_warned: bool,
    sent_ms: HashMap<String, i64>,
    paseo_down_since: Option<Instant>,
    paseo_retry_at: Option<Instant>,
}

struct Notice {
    run_id: String,
    text: String,
}

struct Follow {
    leader: Option<String>,
    of: String,
}

enum Route {
    Wait,
    Follow(Follow),
}

const FAMILY_OPEN: [&str; 3] = ["queued", "working", "blocked"];

fn started_leader(run: &Run) -> Option<&str> {
    run.pane_id
        .strip_prefix(PASEO_PANE_PREFIX)
        .filter(|a| *a != "pending")
}

fn provider_fault(e: &PaseoError) -> bool {
    matches!(
        e,
        PaseoError::Spawn { .. } | PaseoError::Failed { .. } | PaseoError::Reported { .. }
    )
}

fn gone_note(of: &str, leader: Option<&str>) -> String {
    match leader {
        Some(leader) => format!(
            "[waggledance] follow-up of run {of}: its leader {leader} was gone (archived or \
             unreadable), so a new leader carries this request with the facts of run {of}"
        ),
        None => format!(
            "[waggledance] follow-up of run {of}: no leader was ever started for it, so a new \
             leader carries this request with the facts of run {of}"
        ),
    }
}

fn gone_headline(of: &str, leader: Option<&str>) -> String {
    match leader {
        Some(leader) => format!("It follows run {of}, whose leader {leader} is gone"),
        None => format!("It follows run {of}, which never had a leader"),
    }
}

fn withheld_text(run_id: &str, why: &str) -> String {
    format!(
        "not sent again after a daemon restart: {why}. The order is kept in `waggledance runs \
         show {run_id}`; dispatch it again if it is still wanted"
    )
}

fn notice_until() -> String {
    let until =
        time::OffsetDateTime::now_utc() + time::Duration::seconds(NOTICE_WINDOW.as_secs() as i64);
    until
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn notice_expired(until: &str) -> bool {
    match time::OffsetDateTime::parse(until, &time::format_description::well_known::Rfc3339) {
        Ok(at) => at <= time::OffsetDateTime::now_utc(),
        Err(e) => {
            tracing::warn!("delivery could not read notice expiry {until}: {e}");
            false
        }
    }
}

fn pane(agent: Option<&str>) -> String {
    format!("{PASEO_PANE_PREFIX}{}", agent.unwrap_or("pending"))
}

fn settled(state: &paseo::AgentState) -> bool {
    !state.archived
        && state.pending_permissions == 0
        && !LEADER_RUNNING.contains(&state.status.as_str())
}

fn idle_for(
    state: &paseo::AgentState,
    now: time::OffsetDateTime,
    limit: time::Duration,
) -> Option<time::Duration> {
    if !settled(state) {
        return None;
    }
    let updated = time::OffsetDateTime::parse(
        state.updated_at.as_deref()?,
        &time::format_description::well_known::Rfc3339,
    )
    .ok()?;
    let idle = now - updated;
    (idle > limit).then_some(idle)
}

fn notice_text(project: &str, run_id: &str, status: &str) -> String {
    if status == "blocked" {
        format!(
            "[waggledance] {project} leader is waiting for a permission in its Paseo chat \
             (run {run_id}) — approve or deny it there."
        )
    } else if status == "lost" {
        format!(
            "[waggledance] {project} run {run_id} ended without finishing (lost) — read why with \
             waggledance_await {{\"run_id\": \"{run_id}\"}}."
        )
    } else {
        format!(
            "[waggledance] {project} leader finished run {run_id} ({status}) — informational, \
             no action needed; read it with waggledance_await {{\"run_id\": \"{run_id}\"}}."
        )
    }
}

fn finished_together(project: &str, run_ids: &[&str]) -> String {
    format!(
        "[waggledance] {project} leader finished {} runs (done): {} — informational, no action \
         needed; read one with waggledance_await {{\"run_id\": \"<run id>\"}}.",
        run_ids.len(),
        run_ids.join(", ")
    )
}

struct Capacity {
    limits: LimitsConfig,
    load: ActiveLoad,
    spend: Spend,
}

impl Capacity {
    fn unlimited() -> Self {
        Self {
            limits: LimitsConfig::default(),
            load: ActiveLoad::default(),
            spend: Spend::Unknown,
        }
    }

    fn refusal(&self, project: &str, upkeep: bool) -> Option<(Cap, String)> {
        self.limits.refusal(&self.load, project, upkeep, self.spend)
    }

    fn admit(&mut self, project: &str, upkeep: bool) {
        self.load.add(project, upkeep);
    }
}

pub(crate) fn day_start_rfc3339() -> String {
    let start = waggledance_core::usage_rows::day_start_ms(waggledance_core::usage_rows::today());
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(start) * 1_000_000)
        .ok()
        .and_then(|at| {
            at.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default()
}

fn rfc3339_ms(at: &str) -> Option<i64> {
    let at =
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()?;
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).ok()
}

fn minutes_between(from: &str, to: &str) -> i64 {
    let parse = |t: &str| {
        time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()
    };
    match (parse(from), parse(to)) {
        (Some(from), Some(to)) => (to - from).whole_minutes(),
        _ => 0,
    }
}

fn later(at: &str, than: &str) -> bool {
    let parse = |t: &str| {
        time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()
    };
    matches!((parse(at), parse(than)), (Some(at), Some(than)) if at > than)
}

fn leader_reply(logs: &str, task: &str) -> String {
    let head = format!("[User] {}", task.lines().next().unwrap_or_default());
    let at = match logs.rfind(&format!("\n{head}")) {
        Some(at) => at + 1,
        None if logs.starts_with(&head) => 0,
        None => return String::new(),
    };
    let after = &logs[at..];
    if after
        .lines()
        .nth(1)
        .is_some_and(|l| l.starts_with(paseo::USER_MORE))
    {
        return agent_lines(after);
    }
    let whole = after.strip_prefix(&format!("[User] {task}"));
    let rest = whole.unwrap_or(&after[head.len()..]);
    let rest = match rest.split_once(paseo::HOLD_LINE) {
        Some((_, reply)) if whole.is_none() || !task.contains(paseo::HOLD_LINE) => reply,
        _ => rest,
    };
    agent_lines(rest)
}

fn agent_lines(logs: &str) -> String {
    logs.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with(paseo::USER_MARK))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Delivery {
    pub fn new(
        paseo: Arc<dyn Paseo>,
        engine: Arc<Engine>,
        data_dir: PathBuf,
        notify: NotifySlot,
    ) -> Self {
        Self {
            paseo,
            engine,
            data_dir,
            notify,
            state: Arc::default(),
            backoff: [10, 30, 60, 300].map(Duration::from_secs),
            permission_poll: Duration::from_secs(10),
            mode_settle: Duration::from_secs(10),
            mode_poll: Duration::from_secs(1),
            paseo_retry: PASEO_RETRY,
            bounds: Bounds::host(),
            homes: AgentHomes::default(),
        }
    }

    #[cfg(test)]
    fn with_homes(mut self, homes: AgentHomes) -> Self {
        self.homes = homes;
        self
    }

    pub async fn run(self) {
        let mut deliveries = JoinSet::new();
        let mut ticks = tokio::time::interval(TICK);
        let mut discoveries = tokio::time::interval(discovery::EVERY);
        loop {
            tokio::select! {
                _ = ticks.tick() => {
                    while deliveries.try_join_next().is_some() {}
                    self.tick(&mut deliveries).await;
                }
                _ = discoveries.tick() => {
                    self.discover(&mut deliveries);
                    self.sweep_idle_leaders(&mut deliveries);
                }
            }
        }
    }

    fn discover(&self, tasks: &mut JoinSet<()>) {
        if std::mem::replace(&mut self.state.lock().unwrap().discovering, true) {
            return;
        }
        let this = self.clone();
        tasks.spawn(async move {
            discovery::discover(this.paseo.as_ref(), &this.engine, &this.bounds).await;
            this.state.lock().unwrap().discovering = false;
        });
    }

    fn sweep_idle_leaders(&self, tasks: &mut JoinSet<()>) {
        if std::mem::replace(&mut self.state.lock().unwrap().sweeping, true) {
            return;
        }
        let this = self.clone();
        tasks.spawn(async move {
            let now = time::OffsetDateTime::now_utc();
            this.sweep_leaders(now).await;
            this.state.lock().unwrap().sweeping = false;
        });
    }

    async fn sweep_leaders(&self, now: time::OffsetDateTime) {
        let leaders = match self.paseo.all_leaders().await {
            Ok(leaders) => leaders,
            Err(e) => {
                tracing::warn!("idle sweep could not list the leaders: {e}");
                return;
            }
        };
        for id in leaders {
            let state = match self.paseo.inspect(&id).await {
                Ok(state) => state,
                Err(e) => {
                    tracing::warn!("idle sweep could not inspect leader {id}: {e}");
                    continue;
                }
            };
            let carried = self.carried_runs(&id);
            self.pass_on_late_reply(&id, &state, &carried).await;
            let limit = self.idle_limit(&carried);
            let Some(idle) = idle_for(&state, now, limit) else {
                continue;
            };
            if self.family_open(&carried) || self.worker_holds(&carried) {
                continue;
            }
            if paseo::held_work(self.paseo.as_ref(), &self.engine, &id)
                .await
                .is_some()
            {
                continue;
            }
            match self.paseo.archive(&id).await {
                Ok(()) => tracing::info!(
                    leader = %id,
                    idle_minutes = idle.whole_minutes(),
                    "idle sweep archived leader {id}"
                ),
                Err(e) => {
                    tracing::warn!("idle sweep could not archive leader {id}: {e}")
                }
            }
        }
    }

    async fn pass_on_late_reply(&self, leader: &str, state: &paseo::AgentState, carried: &[Run]) {
        let Some(run) = carried.first() else { return };
        if !matches!(run.status.as_str(), "done" | "lost") || !settled(state) {
            return;
        }
        if !state
            .updated_at
            .as_deref()
            .is_some_and(|at| later(at, &run.updated_at))
        {
            return;
        }
        let known = self
            .engine
            .run_final_transcript(&run.id)
            .ok()
            .flatten()
            .unwrap_or_default();
        if known.contains(LATE_REPLY) {
            return;
        }
        let logs = match self.paseo.logs_since(leader, &run.updated_at).await {
            Ok(logs) => logs,
            Err(e) => {
                tracing::warn!("delivery could not read leader {leader} logs: {e}");
                return;
            }
        };
        let reply = agent_lines(&logs);
        if reply.is_empty() {
            return;
        }
        let name = self.name_of(run);
        let caller = match self.engine.run_caller(&run.id) {
            Ok(Some(caller)) if caller != leader => Some(caller),
            _ => None,
        };
        let notice = caller
            .as_deref()
            .filter(|c| !c.starts_with("openclaw:"))
            .map(|_| {
                let text = format!(
                    "[waggledance] {name} leader sent a late reply for run {id} ({status}) — \
                     read it with waggledance_await {{\"run_id\": \"{id}\"}}.",
                    id = run.id,
                    status = run.status,
                );
                (text, notice_until())
            });
        let transcript = format!("{known}\n\n{LATE_REPLY}\n{reply}");
        match self.engine.finish_run(
            &run.id,
            &run.status,
            &run.updated_at,
            Some(&transcript),
            notice.as_ref().map(|(t, u)| (t.as_str(), u.as_str())),
            "delivery",
            Some("late reply"),
        ) {
            Ok(StatusWrite::Applied) => {}
            Ok(refused) => {
                tracing::warn!(
                    "delivery could not record run {}'s late reply: {refused:?}",
                    run.id
                );
                return;
            }
            Err(e) => {
                tracing::warn!("delivery could not record run {}'s late reply: {e}", run.id);
                return;
            }
        }
        self.touch_signal(&run.id);
        if let Err(e) = self.engine.stamp_late_reply(&run.id, &now_rfc3339()) {
            tracing::warn!("delivery could not stamp run {}'s late reply: {e}", run.id);
        }
        let Some(to) = caller.as_deref().and_then(|c| c.strip_prefix("openclaw:")) else {
            return;
        };
        let mailed = paseo::wd_corr(&run.task)
            .and_then(|corr| self.engine.get_task(corr).ok().flatten())
            .and_then(|task| task.last_mail_at)
            .is_some_and(|at| later(&at, &run.updated_at));
        if !mailed {
            let body = format!(
                "late reply: {name} leader {leader} answered after run {} ended {}\n{reply}",
                run.id, run.status
            );
            self.mail(run, to, "progress", &body);
        }
    }

    fn carried_runs(&self, leader: &str) -> Vec<Run> {
        self.engine
            .runs_on_pane(&pane(Some(leader)))
            .unwrap_or_else(|e| {
                tracing::warn!("delivery could not list leader {leader}'s runs: {e}");
                Vec::new()
            })
    }

    fn idle_limit(&self, carried: &[Run]) -> time::Duration {
        let own = carried
            .first()
            .and_then(|run| self.engine.get_project(&run.project_id).ok().flatten())
            .and_then(|p| self.engine.project_settings(&p).0.paseo.leader_idle_minutes);
        let minutes = own.unwrap_or(self.engine.config.paseo.leader_idle_minutes);
        time::Duration::minutes(i64::try_from(minutes).unwrap_or(i64::MAX / 120))
    }

    fn worker_holds(&self, carried: &[Run]) -> bool {
        let Some(run) = carried.first() else {
            return false;
        };
        let Some(session) = crate::ownership::run_session(&run.pane_id) else {
            return false;
        };
        let project = self.engine.get_project(&run.project_id).ok().flatten();
        project.is_some_and(|p| crate::ownership::session_holds_work(&p.root_path, &session))
    }

    fn family_open(&self, carried: &[Run]) -> bool {
        carried.iter().any(|run| {
            if FAMILY_OPEN.contains(&run.status.as_str()) {
                return true;
            }
            match self.family(&run.id) {
                Some((_, family)) => family
                    .iter()
                    .any(|r| FAMILY_OPEN.contains(&r.status.as_str())),
                None => true,
            }
        })
    }

    fn family(&self, of: &str) -> Option<(Vec<Run>, Vec<Run>)> {
        let chain = self
            .engine
            .follow_up_chain(of)
            .map_err(|e| tracing::warn!("delivery could not read run {of}'s chain: {e}"))
            .ok()
            .filter(|chain| !chain.is_empty())?;
        let family = self
            .engine
            .follow_up_family(&chain[0].id)
            .map_err(|e| tracing::warn!("delivery could not read run {of}'s family: {e}"))
            .ok()?;
        Some((chain, family))
    }

    fn continue_as(
        &self,
        run: &Run,
        of: Option<&str>,
        session_alive: bool,
        context_exhausted: bool,
    ) {
        let of = of
            .map(str::to_string)
            .or_else(|| self.engine.run_follow_up_of(&run.id).ok().flatten());
        let previous = of
            .as_deref()
            .and_then(|of| self.engine.get_run(of).ok().flatten());
        let verification = previous.as_ref().and_then(|p| {
            self.engine
                .latest_run_result(&p.id)
                .ok()
                .flatten()
                .map(|r| r.verification)
        });
        let facts = continuation::Facts {
            follow_up_of: of.as_deref(),
            steer: paseo::is_steer(&run.task),
            handoff: self.engine.run_is_handoff(&run.id).unwrap_or(false),
            profile: run.preset_label.as_deref(),
            previous_status: previous.as_ref().map(|p| p.status.as_str()),
            previous_verification: verification.as_deref(),
            session_alive,
            context_exhausted,
        };
        let choice = continuation::choose(&facts);
        if let Err(e) =
            self.engine
                .set_run_continuation(&run.id, choice.continuation.as_str(), &choice.reason)
        {
            tracing::warn!(
                "delivery could not record run {}'s continuation: {e}",
                run.id
            );
        }
    }

    async fn context_exhausted(&self, leader: &str, state: &paseo::AgentState) -> bool {
        if !matches!(state.status.as_str(), "error" | "closed") {
            return false;
        }
        let answered_last = self
            .carried_runs(leader)
            .first()
            .is_some_and(|r| r.status == "done");
        if answered_last {
            return false;
        }
        match self.paseo.last_error(leader).await {
            Ok(error) => error.as_deref().is_some_and(paseo::is_context_overflow),
            Err(e) => {
                tracing::warn!("delivery could not read leader {leader}'s last error: {e}");
                false
            }
        }
    }

    async fn mid_work(&self, leader: &str, state: &paseo::AgentState) -> bool {
        if state.pending_permissions > 0 || self.carries_open(leader) {
            return true;
        }
        if !matches!(self.engine.live_hold(leader, &now_rfc3339()), Ok(None)) {
            return true;
        }
        !matches!(self.paseo.children(leader).await, Ok(kids) if kids.is_empty())
    }

    fn carried_criteria(&self, run: &Run) -> Option<String> {
        let kind = self.engine.run_continuation(&run.id).ok().flatten()?.0;
        let opens = [
            Continuation::Handoff,
            Continuation::Recover,
            Continuation::Fresh,
        ]
        .iter()
        .any(|c| c.as_str() == kind);
        if !opens {
            return None;
        }
        let mut own = self.engine.run_expectation(&run.id).unwrap_or_default();
        if own.criteria.is_none() {
            let of = self.engine.run_follow_up_of(&run.id).ok().flatten()?;
            let inherited = self.engine.run_expectation(&of).ok()?;
            inherited.criteria.as_ref()?;
            own.criteria = inherited.criteria;
            own.expected_revision = own.expected_revision.or(inherited.expected_revision);
            if let Err(e) = self.engine.set_run_expectation(&run.id, &own) {
                tracing::warn!("delivery could not carry criteria to run {}: {e}", run.id);
            }
        }
        let criteria = own.criteria?;
        (!criteria.is_empty()).then(|| {
            format!(
                "[waggledance] criteria to report on: {}",
                criteria.join(", ")
            )
        })
    }

    fn handoff_of(&self, run: &Run, of: &str) -> (String, Vec<String>) {
        let mut olds: Vec<String> = Vec::new();
        if let Some((_, family)) = self.family(of) {
            for leader in family
                .iter()
                .rev()
                .filter(|r| r.id != run.id)
                .filter_map(|r| started_leader(r))
            {
                if !olds.iter().any(|o| o == leader) {
                    olds.push(leader.to_string());
                }
            }
        }
        let own = self
            .engine
            .get_run(of)
            .ok()
            .flatten()
            .and_then(|r| started_leader(&r).map(str::to_string));
        let dispatcher = || {
            self.engine
                .run_caller(&run.id)
                .ok()
                .flatten()
                .filter(|c| !c.is_empty() && c != paseo::WD_CALLER)
        };
        let takes = match own.or_else(dispatcher) {
            Some(leader) => format!(": takes over from leader {leader}"),
            None => format!(": takes over from run {of} (its leader is not recorded yet)"),
        };
        (format!("handoff of run {of}{takes}"), olds)
    }

    fn retire(&self, old: String, deadline: Instant) {
        let this = self.clone();
        tokio::spawn(async move {
            while Instant::now() < deadline {
                match this.paseo.inspect(&old).await {
                    Ok(state) if state.archived => return,
                    Ok(state) if settled(&state) && !this.carries_open(&old) => {
                        match this.paseo.archive(&old).await {
                            Ok(()) => {
                                tracing::info!(leader = %old, "handoff archived leader {old}")
                            }
                            Err(e) => tracing::warn!("handoff could not archive leader {old}: {e}"),
                        }
                        return;
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("handoff could not inspect leader {old}: {e}"),
                }
                tokio::time::sleep(this.permission_poll).await;
            }
        });
    }

    fn carries_open(&self, leader: &str) -> bool {
        self.carried_runs(leader)
            .iter()
            .any(|r| FAMILY_OPEN.contains(&r.status.as_str()))
    }

    async fn tick(&self, deliveries: &mut JoinSet<()>) {
        self.beat();
        let first = !std::mem::replace(&mut self.state.lock().unwrap().recovered, true);
        if first {
            self.recover(deliveries);
        }
        self.requeue_stranded();
        self.flush_notices().await;
        let projects = self
            .engine
            .list_projects_with_queued_paseo_runs()
            .unwrap_or_else(|e| {
                tracing::warn!("delivery could not list queued leader runs: {e}");
                Vec::new()
            });
        let mut queue: Vec<(Run, bool)> = Vec::new();
        for project_id in projects {
            for run in self.deliverable(&project_id) {
                let upkeep = self.is_upkeep(&run);
                queue.push((run, upkeep));
            }
        }
        queue.sort_by_key(|(_, upkeep)| *upkeep);
        let mut capacity = self.capacity();
        let mut answered = None;
        for (run, upkeep) in queue {
            if let Some((cap, why)) = capacity.refusal(&run.project_id, upkeep) {
                self.hold(&run, cap, &why);
                continue;
            }
            if answered.is_none() {
                answered = Some(self.paseo_answers().await);
            }
            if answered == Some(false) {
                break;
            }
            {
                let mut s = self.state.lock().unwrap();
                if !s.inflight.insert(run.id.clone()) {
                    continue;
                }
                s.held.remove(&run.id);
            }
            capacity.admit(&run.project_id, upkeep);
            let this = self.clone();
            deliveries.spawn(async move {
                this.deliver(&run).await;
                this.state.lock().unwrap().inflight.remove(&run.id);
            });
        }
    }

    async fn paseo_answers(&self) -> bool {
        let now = Instant::now();
        if self
            .state
            .lock()
            .unwrap()
            .paseo_retry_at
            .is_some_and(|at| now < at)
        {
            return false;
        }
        let up = paseo::answers(self.paseo.as_ref()).await;
        let mut s = self.state.lock().unwrap();
        if up {
            s.paseo_retry_at = None;
            if let Some(since) = s.paseo_down_since.take() {
                tracing::info!(
                    "Paseo answers again after {}s; delivery resumes claiming queued runs",
                    since.elapsed().as_secs()
                );
            }
        } else {
            if s.paseo_down_since.is_none() {
                tracing::warn!(
                    "Paseo is not answering; delivery leaves queued runs queued and retries every {}s",
                    self.paseo_retry.as_secs()
                );
                s.paseo_down_since = Some(now);
            }
            s.paseo_retry_at = Some(now + self.paseo_retry);
        }
        up
    }

    fn is_upkeep(&self, run: &Run) -> bool {
        matches!(
            self.engine.run_request_id(&run.id),
            Ok(Some(request)) if request.starts_with("upkeep-")
        )
    }

    fn capacity(&self) -> Capacity {
        let limits = self.engine.config.limits.clone();
        if !limits.is_set() {
            return Capacity::unlimited();
        }
        let load = self.engine.active_load().unwrap_or_else(|e| {
            tracing::warn!("delivery could not count active runs: {e}");
            ActiveLoad::default()
        });
        let spend = if limits.daily_budget_usd.is_some() {
            let since = day_start_rfc3339();
            let spend = self.engine.spend_since(&since).unwrap_or(Spend::Unknown);
            if limits
                .daily_budget_usd
                .is_some_and(|budget| !spend.enforced(budget))
                && !std::mem::replace(&mut self.state.lock().unwrap().budget_warned, true)
            {
                tracing::warn!("daily_budget_usd is set but run cost is unknown: not enforced");
            }
            spend
        } else {
            Spend::Unknown
        };
        Capacity {
            limits,
            load,
            spend,
        }
    }

    fn hold(&self, run: &Run, cap: Cap, why: &str) {
        let fresh = self.state.lock().unwrap().held.insert(run.id.clone(), cap) != Some(cap);
        if fresh {
            tracing::info!("run {} stays queued: {why}", run.id);
            self.add_header(&run.id, &format!("[waggledance] queued: {why}"));
        }
    }

    fn beat(&self) {
        let path = paseo::delivery_heartbeat_path(&self.data_dir);
        if let Err(e) = std::fs::create_dir_all(&self.data_dir)
            .and_then(|()| std::fs::write(&path, now_rfc3339()))
        {
            tracing::warn!("delivery heartbeat {} failed: {e}", path.display());
        }
    }

    fn requeue_stranded(&self) {
        let stranded = self.engine.list_claimed_unsent_runs().unwrap_or_else(|e| {
            tracing::warn!("delivery could not list claimed runs: {e}");
            Vec::new()
        });
        for id in stranded {
            if self.state.lock().unwrap().inflight.contains(&id) {
                continue;
            }
            tracing::warn!("run {id} was claimed and never sent; delivery puts it back in line");
            self.set_status(&id, "queued");
        }
    }

    fn outdated(&self, run: &Run) -> Option<String> {
        let request = self.engine.run_request_id(&run.id).ok().flatten();
        let corr = paseo::wd_corr(&run.task).or(request.as_deref());
        if let Some(corr) = corr {
            if let Ok(Some(task)) = self.engine.get_task(corr) {
                if task.state == "closed" {
                    return Some(format!("task {corr} is already closed"));
                }
            }
        }
        let later = self.engine.later_sent_runs(&run.id).unwrap_or_else(|e| {
            tracing::warn!("delivery could not read the runs after {}: {e}", run.id);
            Vec::new()
        });
        let standalone = self
            .engine
            .run_follow_up_of(&run.id)
            .ok()
            .flatten()
            .is_none()
            && !request.as_deref().is_some_and(|r| r.contains(':'));
        later
            .iter()
            .find(|other| {
                let took_over = other.follow_up_of.as_deref() == Some(run.id.as_str())
                    && self.engine.run_is_handoff(&other.run.id).unwrap_or(false);
                let same_order = standalone
                    && other.follow_up_of.is_none()
                    && paseo::task_body(&other.run.task) == paseo::task_body(&run.task);
                took_over || same_order
            })
            .map(|other| format!("run {} already took its place", other.run.id))
    }

    fn withhold(&self, run: &Run, why: &str) {
        tracing::warn!("run {} is not sent again after the restart: {why}", run.id);
        self.end(
            &self.name_of(run),
            run,
            "lost",
            Some(&withheld_text(&run.id, why)),
            None,
            Some(&format!("restart: {why}")),
        );
    }

    fn silent(&self, run: &Run) -> bool {
        let now = time::OffsetDateTime::now_utc();
        time::OffsetDateTime::parse(
            &run.updated_at,
            &time::format_description::well_known::Rfc3339,
        )
        .map_or(true, |at| now - at > SILENT_AFTER)
    }

    fn recover_unsent(&self, run: Run, deliveries: &mut JoinSet<()>) {
        if let Some(why) = self.outdated(&run) {
            return self.withhold(&run, &why);
        }
        if self.engine.run_claimed_unsent(&run.id).unwrap_or(false) {
            match self.silent(&run) {
                true => self.withhold(&run, "it was claimed over 24 hours ago and never sent"),
                false => self.set_status(&run.id, "queued"),
            }
            return;
        }
        if !self.state.lock().unwrap().inflight.insert(run.id.clone()) {
            return;
        }
        let this = self.clone();
        deliveries.spawn(async move {
            let carrier = loop {
                match this.paseo.run_leaders(&run.project_id, &run.id).await {
                    Ok(ids) => break ids.into_iter().next(),
                    Err(e) => {
                        tracing::warn!("delivery could not look for run {}'s leader: {e}", run.id);
                        tokio::time::sleep(this.paseo_retry).await;
                    }
                }
            };
            match carrier {
                Some(agent) => {
                    let wd = matches!(
                        this.engine.run_caller(&run.id),
                        Ok(Some(c)) if c == paseo::WD_CALLER
                    );
                    this.sent(&run, &agent, wd, &now_rfc3339());
                    let run = Run {
                        pane_id: pane(Some(&agent)),
                        ..run.clone()
                    };
                    this.watch_again(&run, &agent).await;
                }
                None => this.withhold(&run, UNKNOWN_DELIVERY),
            }
            this.state.lock().unwrap().inflight.remove(&run.id);
        });
    }

    async fn watch_again(&self, run: &Run, agent: &str) {
        let unseen = Ok(TurnEnd::Other {
            status: UNFINISHED.to_string(),
            message: "daemon restarted before the leader's turn end was seen".to_string(),
        });
        self.follow_turn(&self.name_of(run), run, agent, unseen, &run.task)
            .await;
    }

    fn drop_outdated_queue(&self) {
        let projects = self
            .engine
            .list_projects_with_queued_paseo_runs()
            .unwrap_or_default();
        for project in projects {
            for run in self
                .engine
                .list_queued_paseo_runs(&project)
                .unwrap_or_default()
            {
                if let Some(why) = self.outdated(&run) {
                    self.withhold(&run, &why);
                }
            }
        }
    }

    fn recover(&self, deliveries: &mut JoinSet<()>) {
        self.drop_outdated_queue();
        let runs = self.engine.list_inflight_paseo_runs().unwrap_or_else(|e| {
            tracing::warn!("delivery could not list in-flight leader runs: {e}");
            Vec::new()
        });
        for run in runs {
            let Some(agent) = started_leader(&run).map(str::to_string) else {
                if run.status == "working" {
                    self.recover_unsent(run, deliveries);
                }
                continue;
            };
            if !self.state.lock().unwrap().inflight.insert(run.id.clone()) {
                continue;
            }
            let this = self.clone();
            deliveries.spawn(async move {
                this.watch_again(&run, &agent).await;
                this.state.lock().unwrap().inflight.remove(&run.id);
            });
        }
    }

    fn deliverable(&self, project_id: &str) -> Vec<Run> {
        let runs = self
            .engine
            .list_queued_paseo_runs(project_id)
            .map_err(|e| tracing::warn!("delivery could not list queued runs: {e}"))
            .unwrap_or_default();
        let runs: Vec<Run> = runs
            .into_iter()
            .filter(|run| self.dependencies_met(run))
            .collect();
        let s = self.state.lock().unwrap();
        runs.into_iter()
            .filter(|run| {
                s.not_before
                    .get(&run.id)
                    .is_none_or(|at| Instant::now() >= *at)
                    && !s.inflight.contains(&run.id)
            })
            .collect()
    }

    fn dependencies_met(&self, run: &Run) -> bool {
        let deps = match self.engine.run_dependencies(&run.id) {
            Ok(deps) => deps,
            Err(e) => {
                tracing::warn!(
                    "delivery could not read dependencies of run {}: {e}",
                    run.id
                );
                return false;
            }
        };
        match dependency_gate(&deps) {
            DependencyGate::Ready => true,
            DependencyGate::Waiting => false,
            DependencyGate::Blocked(reason) => {
                match self.engine.update_run_status(
                    &run.id,
                    "blocked",
                    &now_rfc3339(),
                    None,
                    None,
                    "delivery",
                    Some(&reason),
                ) {
                    Ok(StatusWrite::Applied) => {}
                    Ok(refused) => tracing::warn!(
                        "delivery could not block run {} on its dependencies: {refused:?}",
                        run.id
                    ),
                    Err(e) => tracing::warn!("delivery could not block run {}: {e}", run.id),
                }
                false
            }
        }
    }

    fn name_of(&self, run: &Run) -> String {
        match self.engine.get_project(&run.project_id) {
            Ok(Some(p)) => p.name,
            _ => run.project_id.clone(),
        }
    }

    async fn deliver(&self, run: &Run) {
        match self.engine.claim_queued_run(&run.id) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                tracing::warn!("delivery could not claim run {}: {e}", run.id);
                return;
            }
        }
        let name = self.name_of(run);
        let project = match self.engine.get_project(&run.project_id) {
            Ok(Some(p)) => p,
            Ok(None) => {
                let error = format!("project {} is not registered", run.project_id);
                return self.presend_failed(&name, run, &error);
            }
            Err(e) => return self.presend_failed(&name, run, &e.to_string()),
        };
        let config = &self.engine.config.paseo;
        let timeout = Duration::from_secs(config.turn_timeout_secs);
        let deadline = Instant::now() + timeout;
        let (settings, warnings) = self.engine.project_settings(&project);
        for warning in warnings {
            tracing::warn!("delivery for {name}: {warning}");
        }
        let runtime = self.engine.run_leader_runtime(&run.id).unwrap_or_else(|e| {
            tracing::warn!(
                "delivery could not read run {}'s runtime override: {e}",
                run.id
            );
            Default::default()
        });
        let mut paseo_settings = settings.paseo.clone();
        if let Some(provider) = runtime.provider.as_ref() {
            paseo_settings.provider = Some(provider.clone());
        }
        if let Some(mode) = runtime.mode.as_ref() {
            paseo_settings.mode = Some(mode.clone());
        }
        if let Some(thinking) = runtime.thinking.as_ref() {
            paseo_settings.thinking = Some(thinking.clone());
        }
        let wd = matches!(self.engine.run_caller(&run.id), Ok(Some(c)) if c == paseo::WD_CALLER);
        let mode = paseo::leader_mode(config, &paseo_settings, &project.id);
        if let Err(why) = paseo::check_mode_allowed(&mode, &settings.permissions) {
            self.end(&name, run, "lost", Some(&why), None, None);
            return;
        }
        let handoff = self.engine.run_is_handoff(&run.id).unwrap_or(false);
        let mut note = None;
        let mut olds = Vec::new();
        let mut takes_over: Option<(String, String)> = None;
        let reviewer = continuation::is_reviewer(run.preset_label.as_deref());
        let route = match self.engine.run_follow_up_of(&run.id) {
            Ok(Some(_)) if reviewer => None,
            Ok(Some(of)) if handoff => {
                let (line, leaders) = self.handoff_of(run, &of);
                note = Some(format!("[waggledance] {line}"));
                olds = leaders;
                takes_over = Some((format!("It is a {line}"), of));
                None
            }
            Ok(Some(of)) => self.follow_up_of(run, &of),
            Ok(None) => (wd && runtime.is_empty() && !reviewer)
                .then(|| self.follow_up(run))
                .flatten()
                .map(Route::Follow),
            Err(e) => {
                tracing::warn!(
                    "delivery could not read run {}'s follow-up link: {e}",
                    run.id
                );
                (wd && runtime.is_empty() && !reviewer)
                    .then(|| self.follow_up(run))
                    .flatten()
                    .map(Route::Follow)
            }
        };
        let prompt = match route {
            Some(Route::Wait) => {
                self.wait_in_line(&run.id);
                return;
            }
            Some(Route::Follow(follow)) => {
                let of = follow.of.as_str();
                let state = match follow.leader.as_deref() {
                    Some(leader) => Some(self.paseo.inspect(leader).await),
                    None => None,
                };
                match (follow.leader.as_deref(), state) {
                    (Some(_), Some(Ok(state)))
                        if !state.archived && LEADER_RUNNING.contains(&state.status.as_str()) =>
                    {
                        self.wait_in_line(&run.id);
                        return;
                    }
                    (Some(leader), Some(Ok(state))) if !state.archived => {
                        if paseo::is_steer(&run.task)
                            || !self.context_exhausted(leader, &state).await
                        {
                            self.continue_as(run, Some(of), true, false);
                            return self.follow_on(&name, run, leader, &mode, timeout, wd).await;
                        }
                        if self.mid_work(leader, &state).await {
                            self.wait_in_line(&run.id);
                            return;
                        }
                        self.continue_as(run, Some(of), true, true);
                        let line =
                            format!("handoff of run {of}: leader {leader} is out of context");
                        note = Some(format!("[waggledance] {line}"));
                        olds = vec![leader.to_string()];
                        let prior = takeover::read(&self.engine, of);
                        takeover::prompt(
                            &run.task,
                            &run.id,
                            &format!("It is a {line}"),
                            prior.as_ref(),
                        )
                    }
                    (leader, _) if paseo::is_steer(&run.task) => {
                        self.continue_as(run, Some(of), false, false);
                        let why = format!(
                            "steer note for run {of} not delivered: its leader {} is gone, and a \
                             steer never opens a leader",
                            leader.unwrap_or("was never started")
                        );
                        return self.lose(&name, run, None, &why);
                    }
                    (leader, _) => {
                        note = Some(gone_note(of, leader));
                        self.continue_as(run, Some(of), false, false);
                        let prior = takeover::read(&self.engine, of);
                        takeover::prompt(
                            &run.task,
                            &run.id,
                            &gone_headline(of, leader),
                            prior.as_ref(),
                        )
                    }
                }
            }
            None => {
                self.continue_as(run, None, false, false);
                match &takes_over {
                    Some((headline, of)) => {
                        let prior = takeover::read(&self.engine, of);
                        takeover::prompt(&run.task, &run.id, headline, prior.as_ref())
                    }
                    None => run.task.clone(),
                }
            }
        };
        let prompt = match self.carried_criteria(run) {
            Some(line) => format!("{prompt}\n\n{line}"),
            None => prompt,
        };
        let prompt = paseo::with_hold_line(&prompt);
        let start = match paseo::resolve_leader(
            self.paseo.as_ref(),
            config,
            &paseo_settings,
            &project,
            &run.id,
            wd,
        )
        .await
        {
            Ok(start) => start,
            Err(e) => return self.presend_failed(&name, run, &e.to_string()),
        };
        let sent_at = now_rfc3339();
        tracing::info!(
            run = %run.id,
            workspace = %start.workspace,
            reason = start.reason,
            "delivery starts the {name} leader"
        );
        let mut header = format!(
            "[waggledance] leader started in Paseo workspace {} ({})",
            start.workspace, start.reason
        );
        if let Some(note) = note {
            header.push('\n');
            header.push_str(&note);
        }
        self.state
            .lock()
            .unwrap()
            .headers
            .insert(run.id.clone(), header);
        let request_id = self.engine.run_request_id(&run.id).unwrap_or_else(|e| {
            tracing::warn!("delivery could not read run {}'s request id: {e}", run.id);
            None
        });
        let env = paseo::filter_env(
            paseo::leader_env(&run.id, request_id.as_deref()),
            &settings.permissions,
        );
        let policy = &self.engine.config.routing;
        let routed = policy.is_set() && paseo_settings.provider.as_deref().unwrap_or("").is_empty();
        let mut start = start;
        let mut excluded: Vec<String> = Vec::new();
        let mut fallback: Option<String> = None;
        if routed {
            match self.route(policy, &excluded).await {
                Some((provider, _)) => start.provider = provider,
                None => {
                    return self.presend_failed(
                        &name,
                        run,
                        "no provider in the [routing] policy is available",
                    )
                }
            }
        }
        if let Err(e) = self.engine.mark_run_sending(&run.id) {
            return self.presend_failed(&name, run, &format!("could not record the send: {e}"));
        }
        let (agent, outcome) = loop {
            self.record_route(run, &start.provider, fallback.as_deref());
            let spec = start.spec(&prompt, env.clone());
            let started = self.paseo.run_and_wait(&spec, timeout);
            let retired = std::sync::atomic::AtomicBool::new(false);
            let found: Mutex<Option<String>> = Mutex::new(None);
            let finder = async {
                let id = self.new_leader(&project.id, &run.id).await;
                *found.lock().unwrap() = Some(id.clone());
                self.set_pane(&run.id, Some(&id));
                if !retired.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    olds.iter()
                        .for_each(|old| self.retire(old.clone(), deadline));
                }
                self.check_mode(run, &id, &mode).await;
            };
            tokio::pin!(started, finder);
            let mut checked = false;
            let result = loop {
                tokio::select! {
                    result = &mut started => break result,
                    () = &mut finder, if !checked => checked = true,
                }
            };
            match result {
                Ok((id, end)) => {
                    if !checked && found.lock().unwrap().is_some() {
                        finder.await;
                    } else if !checked {
                        if !retired.swap(true, std::sync::atomic::Ordering::SeqCst) {
                            olds.iter()
                                .for_each(|old| self.retire(old.clone(), deadline));
                        }
                        self.check_mode(run, &id, &mode).await;
                    }
                    self.sent(run, &id, wd, &sent_at);
                    break (Some(id), Ok(end));
                }
                Err(e) => {
                    let id = if matches!(e, PaseoError::PromptFile(_) | PaseoError::Spawn { .. }) {
                        None
                    } else {
                        let found = found.lock().unwrap().clone();
                        match found {
                            Some(id) => Some(id),
                            None => self
                                .paseo
                                .run_leaders(&project.id, &run.id)
                                .await
                                .ok()
                                .and_then(|ids| ids.into_iter().next()),
                        }
                    };
                    if id.is_none() && routed && provider_fault(&e) {
                        let failed = start.provider.clone();
                        excluded.push(failed.clone());
                        match self.route(policy, &excluded).await {
                            Some((next, why)) => {
                                let step = format!(
                                    "{failed} failed to start the leader: {e}; fell back to {next} ({why})"
                                );
                                fallback = Some(match fallback.take() {
                                    Some(earlier) => format!("{earlier}; {step}"),
                                    None => step,
                                });
                                start.provider = next;
                                continue;
                            }
                            None => {
                                let end = format!(
                                    "{failed} failed to start the leader: {e}; no provider left in the policy"
                                );
                                fallback = Some(match fallback.take() {
                                    Some(earlier) => format!("{earlier}; {end}"),
                                    None => end,
                                });
                                self.record_route(run, &failed, fallback.as_deref());
                            }
                        }
                    }
                    if let Some(id) = &id {
                        self.sent(run, id, wd, &sent_at);
                    }
                    break (id, Err(e));
                }
            }
        };
        let run = Run {
            pane_id: pane(agent.as_deref()),
            ..run.clone()
        };
        self.settle(&name, &run, agent.as_deref(), outcome, &prompt)
            .await;
    }

    async fn settle(
        &self,
        name: &str,
        run: &Run,
        agent: Option<&str>,
        end: paseo::Result<TurnEnd>,
        sent: &str,
    ) {
        match (agent, end) {
            (_, Err(e @ (PaseoError::Spawn { .. } | PaseoError::PromptFile(_)))) => {
                self.presend_failed(name, run, &e.to_string())
            }
            (Some(agent), end) => self.follow_turn(name, run, agent, end, sent).await,
            (None, Ok(TurnEnd::Completed)) => self.done(name, run, None, sent).await,
            (None, Ok(TurnEnd::Permission)) => self.lose(name, run, None, "permission requested"),
            (None, Ok(TurnEnd::Other { status, message })) => self.lose(
                name,
                run,
                None,
                &format!("paseo reported {status}: {message}"),
            ),
            (None, Err(e)) => self.lose(name, run, None, &e.to_string()),
        }
    }

    async fn follow_turn(
        &self,
        name: &str,
        run: &Run,
        agent: &str,
        mut end: paseo::Result<TurnEnd>,
        sent: &str,
    ) {
        let timeout = Duration::from_secs(self.engine.config.paseo.turn_timeout_secs);
        let mut unread = 0;
        loop {
            if matches!(&end, Ok(TurnEnd::Other { status, .. }) if status == "idle") {
                end = Ok(TurnEnd::Completed);
            }
            let why = match end {
                Ok(TurnEnd::Completed) => match self.wait_out_hold(run, agent).await {
                    Some(next) => {
                        end = next;
                        continue;
                    }
                    None => return self.done(name, run, Some(agent), sent).await,
                },
                Ok(TurnEnd::Permission) => {
                    if let Some(why) = self.hold_for_permission(name, run, agent).await {
                        return self.gone(name, run, agent, &why);
                    }
                    end = self.paseo.wait(agent, timeout).await;
                    continue;
                }
                Ok(TurnEnd::Other { status, message }) if status != UNFINISHED => {
                    let why = format!("paseo reported {status}: {message}");
                    return self.lose(name, run, Some(agent), &why);
                }
                Ok(TurnEnd::Other { status, message }) => {
                    format!("paseo reported {status}: {message}")
                }
                Err(e) => e.to_string(),
            };
            match self.paseo.inspect(agent).await {
                Ok(state) if state.archived => {
                    return self.gone(name, run, agent, &format!("archived; {why}"))
                }
                Ok(_) => unread = 0,
                Err(e) if e.unreachable() && !paseo::answers(self.paseo.as_ref()).await => {
                    tracing::warn!(
                        "delivery keeps run {} working: Paseo is not answering ({e})",
                        run.id
                    );
                }
                Err(e) => {
                    unread += 1;
                    if unread >= UNREAD_LIMIT {
                        let why = format!("{why}; its state could not be read: {e}");
                        return self.gone(name, run, agent, &why);
                    }
                }
            }
            tracing::info!(
                run = %run.id,
                leader = agent,
                "delivery keeps run {} working: its leader is still at work ({why})",
                run.id
            );
            tokio::time::sleep(self.permission_poll).await;
            end = self.paseo.wait(agent, timeout).await;
        }
    }

    async fn wait_out_hold(&self, run: &Run, agent: &str) -> Option<paseo::Result<TurnEnd>> {
        let mut held = paseo::held_work(self.paseo.as_ref(), &self.engine, agent).await;
        let mut last = held.as_ref()?.hold.clone();
        let mut baseline = None;
        while let Some(wait) = held {
            self.add_header(
                &run.id,
                &format!("[waggledance] leader {agent} is {}", wait.why),
            );
            last = wait.hold.or(last);
            let timeout = Duration::from_secs(self.engine.config.paseo.turn_timeout_secs);
            loop {
                tokio::time::sleep(self.permission_poll).await;
                match self.paseo.inspect(agent).await {
                    Ok(state) if state.archived => {
                        return Some(Ok(TurnEnd::Other {
                            status: "archived".into(),
                            message: "archived while held".into(),
                        }))
                    }
                    Ok(state) => {
                        let first = baseline.get_or_insert_with(|| state.updated_at.clone());
                        if *first != state.updated_at {
                            *first = state.updated_at.clone();
                            return Some(match state.status.as_str() {
                                "running" | "initializing" => self.paseo.wait(agent, timeout).await,
                                _ => Ok(TurnEnd::Completed),
                            });
                        }
                    }
                    Err(e) => tracing::warn!("delivery could not inspect leader {agent}: {e}"),
                }
                held = paseo::held_work(self.paseo.as_ref(), &self.engine, agent).await;
                if held.is_none() {
                    break;
                }
            }
        }
        if let Some(hold) = last.filter(|h| h.until.as_str() <= now_rfc3339().as_str()) {
            let line = format!(
                "[waggledance] hold expired after {} min ({})",
                minutes_between(&hold.set_at, &hold.until),
                hold.why
            );
            self.add_header(&run.id, &line);
        }
        None
    }

    async fn hold_for_permission(&self, name: &str, run: &Run, agent: &str) -> Option<String> {
        self.end(name, run, "blocked", None, Some(agent), None);
        let mut unread = 0;
        loop {
            tokio::time::sleep(self.permission_poll).await;
            match self.paseo.inspect(agent).await {
                Ok(s) if s.archived => {
                    return Some("archived while a permission was pending".to_string())
                }
                Ok(s) if s.pending_permissions == 0 => return None,
                Ok(_) => unread = 0,
                Err(e) if e.unreachable() && !paseo::answers(self.paseo.as_ref()).await => {
                    tracing::warn!(
                        "delivery could not inspect leader {agent}: Paseo is not answering ({e})"
                    );
                }
                Err(e) => {
                    tracing::warn!("delivery could not inspect leader {agent}: {e}");
                    unread += 1;
                    if unread >= UNREAD_LIMIT {
                        return Some(format!("its state could not be read: {e}"));
                    }
                }
            }
        }
    }

    fn follow_up(&self, run: &Run) -> Option<Follow> {
        let corr = paseo::wd_corr(&run.task)?;
        let original = self
            .engine
            .run_by_request(&run.project_id, corr)
            .ok()
            .flatten()?;
        if original.id == run.id {
            return None;
        }
        let leader = self.engine.get_task(corr).ok().flatten()?.leader_id?;
        Some(Follow {
            leader: Some(leader),
            of: original.id,
        })
    }

    fn follow_up_of(&self, run: &Run, of: &str) -> Option<Route> {
        let (chain, family) = self.family(of)?;
        let handoffs = self
            .engine
            .family_handoffs(&chain[0].id)
            .unwrap_or_else(|e| {
                tracing::warn!("delivery could not read run {of}'s handoffs: {e}");
                HashSet::new()
            });
        let mut before = true;
        let mut candidates: Vec<&Run> = Vec::new();
        for r in &family {
            if r.id == run.id {
                before = false;
            } else if before || handoffs.contains(&r.id) {
                candidates.push(r);
            }
        }
        if candidates
            .iter()
            .any(|r| FAMILY_OPEN.contains(&r.status.as_str()))
        {
            return Some(Route::Wait);
        }
        let leader = candidates.iter().rev().find_map(|r| started_leader(r));
        Some(Route::Follow(Follow {
            leader: leader.map(str::to_string),
            of: of.to_string(),
        }))
    }

    async fn follow_on(
        &self,
        name: &str,
        run: &Run,
        leader: &str,
        mode: &str,
        timeout: Duration,
        wd: bool,
    ) {
        self.check_mode(run, leader, mode).await;
        if let Err(e) = self.engine.mark_run_sending(&run.id) {
            return self.presend_failed(name, run, &format!("could not record the send: {e}"));
        }
        self.sent(run, leader, wd, &now_rfc3339());
        let run = Run {
            pane_id: pane(Some(leader)),
            ..run.clone()
        };
        let text = paseo::with_hold_line(&run.task);
        let end = self.paseo.send_and_wait(leader, &text, timeout).await;
        self.settle(name, &run, Some(leader), end, &text).await;
    }

    async fn new_leader(&self, project_id: &str, run_id: &str) -> String {
        loop {
            if let Ok(ids) = self.paseo.run_leaders(project_id, run_id).await {
                if let Some(id) = ids.into_iter().next() {
                    return id;
                }
            }
            tokio::time::sleep(self.mode_poll).await;
        }
    }

    async fn route(&self, policy: &RoutingConfig, excluded: &[String]) -> Option<(String, String)> {
        let available = match self.paseo.providers().await {
            Ok(listed) => listed,
            Err(e) => {
                tracing::warn!("delivery could not list Paseo providers for routing: {e}");
                policy
                    .providers
                    .iter()
                    .map(|p| p.provider.clone())
                    .collect()
            }
        };
        routing::pick(&policy.providers, &available, excluded)
    }

    fn record_route(&self, run: &Run, provider: &str, fallback: Option<&str>) {
        if let Err(e) = self.engine.set_run_route(&run.id, provider, fallback) {
            tracing::warn!("delivery could not record run {}'s provider: {e}", run.id);
        }
    }

    async fn check_mode(&self, run: &Run, id: &str, mode: &str) {
        let check = paseo::ensure_mode(
            self.paseo.as_ref(),
            id,
            mode,
            self.mode_settle,
            self.mode_poll,
        )
        .await;
        let effective = match &check {
            ModeCheck::Matched | ModeCheck::Repaired => Some(mode.to_string()),
            ModeCheck::Mismatch { runtime } => runtime.clone(),
            ModeCheck::Skipped => None,
        };
        if let Err(e) = self
            .engine
            .set_run_modes(&run.id, mode, effective.as_deref())
        {
            tracing::warn!(
                "delivery could not record run {}'s leader mode: {e}",
                run.id
            );
        }
        let ModeCheck::Mismatch { runtime } = check else {
            return;
        };
        let runtime = runtime.as_deref().unwrap_or("unknown");
        tracing::warn!(run = %run.id, agent = id, asked = mode, runtime, "delivery leader runs in the wrong mode");
        let line = format!(
            "[waggledance] leader {id} runs in mode {runtime}, asked {mode}; set it in Paseo"
        );
        self.add_header(&run.id, &line);
    }

    fn add_header(&self, run_id: &str, line: &str) {
        let mut s = self.state.lock().unwrap();
        match s.headers.get_mut(run_id) {
            Some(header) if header.lines().any(|l| l == line) => {}
            Some(header) => {
                header.push('\n');
                header.push_str(line);
            }
            None => {
                s.headers.insert(run_id.to_string(), line.to_string());
            }
        }
    }

    fn mail(&self, run: &Run, to: &str, kind: &str, body: &str) {
        let corr = paseo::wd_corr(&run.task).unwrap_or(&run.id);
        let now = now_rfc3339();
        if let Err(e) =
            self.engine
                .insert_inbox_message(to, corr, &run.project_id, kind, body, &now)
        {
            tracing::warn!("delivery could not mail {to} about run {}: {e}", run.id);
        }
    }

    async fn done(&self, name: &str, run: &Run, agent: Option<&str>, sent: &str) {
        let logs = match agent {
            Some(agent) => self
                .paseo
                .logs_since(agent, &run.baseline)
                .await
                .unwrap_or_else(|e| {
                    tracing::warn!("delivery could not read leader {agent} logs: {e}");
                    String::new()
                }),
            None => String::new(),
        };
        let reply = leader_reply(&logs, sent);
        let reply = if reply.trim().is_empty() {
            format!("{NO_REPLY} (leader {})", agent.unwrap_or("not started"))
        } else {
            reply
        };
        self.end(name, run, "done", Some(&reply), agent, None);
    }

    fn gone(&self, name: &str, run: &Run, agent: &str, why: &str) {
        let transcript = format!("the leader {agent} is gone without a result ({why})");
        self.end(name, run, "lost", Some(&transcript), Some(agent), None);
    }

    fn lose(&self, name: &str, run: &Run, agent: Option<&str>, why: &str) {
        let transcript = format!("{MAY_STILL_FINISH} ({why})");
        self.end(name, run, "lost", Some(&transcript), agent, None);
    }

    fn presend_failed(&self, name: &str, run: &Run, error: &str) {
        self.set_pane(&run.id, None);
        let run = Run {
            pane_id: pane(None),
            ..run.clone()
        };
        let attempts = self
            .engine
            .run_attempts(&run.id)
            .ok()
            .flatten()
            .unwrap_or(0)
            + 1;
        tracing::warn!("delivery of run {} failed before the send: {error}", run.id);
        match self.engine.requeue_run(&run.id) {
            Ok(Requeue::Capped) => {
                tracing::warn!("delivery stopped requeueing run {}: cap reached", run.id);
                return self.end(
                    name,
                    &run,
                    "lost",
                    Some(error),
                    None,
                    Some("requeue cap reached"),
                );
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("delivery could not requeue run {}: {e}", run.id),
        }
        let wait = self.backoff[(attempts as usize - 1).min(self.backoff.len() - 1)];
        self.state
            .lock()
            .unwrap()
            .not_before
            .insert(run.id, Instant::now() + wait);
    }

    fn end(
        &self,
        name: &str,
        run: &Run,
        status: &str,
        transcript: Option<&str>,
        leader: Option<&str>,
        reason: Option<&str>,
    ) {
        let first = transcript
            .and_then(|t| t.lines().next())
            .unwrap_or_default();
        let transcript = transcript.map(|text| {
            let header = self.state.lock().unwrap().headers.remove(&run.id);
            header.map_or_else(|| text.to_string(), |h| format!("{h}\n\n{text}"))
        });
        let store = self.notify.lock().unwrap().clone();
        if let Some(store) = store {
            orchestrate::enqueue_run_notice(&store, run, status);
        }
        let reply_route = match self.engine.run_reply_route(&run.id) {
            Ok(route) => route,
            Err(e) => {
                tracing::warn!(
                    "delivery could not read reply route for run {}: {e}",
                    run.id
                );
                None
            }
        };
        let now = now_rfc3339();
        let notice = if let Some(route_id) = reply_route {
            let event = match status {
                "blocked" => Some((
                    ReplyKind::ApprovalRequired,
                    Some(run.updated_at.as_str()),
                    format!(
                        "{name} leader of run {} is waiting for a permission; approve or deny it in the leader's Paseo chat.",
                        run.id
                    ),
                )),
                "done" => Some((
                    ReplyKind::Completed,
                    None,
                    format!(
                        "{name} leader finished run {}; no result report was mailed.",
                        run.id
                    ),
                )),
                "lost" => Some((
                    ReplyKind::Completed,
                    None,
                    format!(
                        "{name} run {} ended without finishing (lost).",
                        run.id
                    ),
                )),
                _ => None,
            };
            if let Some((kind, discriminator, text)) = event {
                let ev = ReplyEvent {
                    event_id: reply_event_id(&run.id, kind, discriminator),
                    route_id,
                    project_id: run.project_id.clone(),
                    run_id: run.id.clone(),
                    kind,
                    status: status.to_string(),
                    text,
                    created_at: now.clone(),
                };
                if let Err(e) = self.engine.accept_reply_event(&ev, &now) {
                    tracing::warn!(
                        "delivery could not accept reply event for run {}: {e}",
                        run.id
                    );
                }
            }
            None
        } else {
            let caller = match self.engine.run_caller(&run.id) {
                Ok(Some(caller)) if Some(caller.as_str()) != leader => Some(caller),
                _ => None,
            };
            let mailbox = caller.as_deref().and_then(|c| c.strip_prefix("openclaw:"));
            if let (Some(to), "lost") = (mailbox, status) {
                let leader = leader.unwrap_or("(not started)");
                let body = format!("{name} leader {leader} lost run {}: {first}", run.id);
                self.mail(run, to, "error", &body);
            }
            let caller = caller.filter(|c| !c.starts_with("openclaw:"));
            let until = notice_until();
            caller.map(|_| (notice_text(name, &run.id, status), until))
        };
        let notice = notice
            .as_ref()
            .map(|(text, until)| (text.as_str(), until.as_str()));
        match self.engine.finish_run(
            &run.id,
            status,
            &now,
            transcript.as_deref(),
            notice,
            "delivery",
            reason,
        ) {
            Ok(StatusWrite::Applied) => self.record_cost(run, status, leader, &now),
            Ok(refused) => {
                tracing::warn!("delivery could not end run {}: {refused:?}", run.id);
            }
            Err(e) => tracing::warn!("delivery could not end run {}: {e}", run.id),
        }
    }

    fn record_cost(&self, run: &Run, status: &str, leader: Option<&str>, ended_at: &str) {
        if FAMILY_OPEN.contains(&status) {
            return;
        }
        let from = self.state.lock().unwrap().sent_ms.remove(&run.id);
        let (Some(agent), Some(from), Some(to)) = (leader, from, rfc3339_ms(ended_at)) else {
            return;
        };
        let Some(project) = self.engine.get_project(&run.project_id).ok().flatten() else {
            return;
        };
        let window = match agent_usage::paseo_window_cost(
            &self.homes,
            agent,
            &project.root_path,
            from,
            to,
        ) {
            Ok(Some(window)) => window,
            Ok(None) => return,
            Err(e) => {
                tracing::warn!("delivery could not read run {}'s runner cost: {e}", run.id);
                return;
            }
        };
        if let Err(e) = self
            .engine
            .record_run_cost(&run.id, &window.key, from, to, window.total)
        {
            tracing::warn!("delivery could not record run {}'s cost: {e}", run.id);
        }
    }

    fn touch_signal(&self, run_id: &str) {
        if let Err(e) = self.engine.touch_run_signal(run_id, &now_rfc3339()) {
            tracing::warn!("delivery could not stamp run {run_id}'s signal: {e}");
        }
    }

    async fn flush_notices(&self) {
        let pending = self.engine.pending_notices().unwrap_or_else(|e| {
            tracing::warn!("delivery could not read pending notices: {e}");
            Vec::new()
        });
        let mut batches: Vec<(String, Vec<Notice>)> = Vec::new();
        for (run_id, caller, text, until) in pending {
            if notice_expired(&until) {
                tracing::warn!("delivery dropped a notice to {caller} after 1h");
                if let Err(e) = self.engine.set_notice_state(&run_id, "dropped") {
                    tracing::warn!("delivery could not mark run {run_id}'s notice dropped: {e}");
                }
                continue;
            }
            if caller.starts_with("openclaw:") {
                continue;
            }
            match batches.iter_mut().find(|(c, _)| *c == caller) {
                Some((_, batch)) => batch.push(Notice { run_id, text }),
                None => batches.push((caller, vec![Notice { run_id, text }])),
            }
        }
        for (caller, batch) in batches {
            let quiet = self.state.lock().unwrap().quiet_until.get(&caller).copied();
            let ready = quiet.is_none_or(|at| Instant::now() >= at)
                && match self.paseo.inspect(&caller).await {
                    Ok(s) => s.status == "idle",
                    Err(e) => {
                        tracing::warn!("delivery could not inspect caller {caller}: {e}");
                        false
                    }
                };
            if ready {
                let text = self.join_notices(&batch);
                match self.paseo.send(&caller, &text).await {
                    Ok(()) => {
                        self.state
                            .lock()
                            .unwrap()
                            .quiet_until
                            .insert(caller, Instant::now() + NOTICE_GAP);
                        for notice in &batch {
                            if let Err(e) = self.engine.set_notice_state(&notice.run_id, "sent") {
                                tracing::warn!(
                                    "delivery could not mark run {}'s notice sent: {e}",
                                    notice.run_id
                                );
                            }
                        }
                        continue;
                    }
                    Err(e) => tracing::warn!("delivery could not notify caller {caller}: {e}"),
                }
            }
        }
    }

    fn join_notices(&self, batch: &[Notice]) -> String {
        let finished = |n: &Notice| {
            let run = self.engine.get_run(&n.run_id).ok().flatten()?;
            let name = self.name_of(&run);
            (n.text == notice_text(&name, &n.run_id, "done")).then_some(name)
        };
        let mut lines: Vec<(Option<String>, Vec<&Notice>)> = Vec::new();
        for notice in batch {
            let project = finished(notice);
            let same = lines
                .iter_mut()
                .find(|(of, _)| project.is_some() && *of == project);
            match same {
                Some((_, members)) => members.push(notice),
                None => lines.push((project, vec![notice])),
            }
        }
        lines
            .iter()
            .map(|(project, members)| match (project, members.as_slice()) {
                (Some(project), [_, _, ..]) => {
                    let ids: Vec<&str> = members.iter().map(|n| n.run_id.as_str()).collect();
                    finished_together(project, &ids)
                }
                _ => members[0].text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn wait_in_line(&self, run_id: &str) {
        if let Err(e) = self.engine.unclaim_run(run_id, &now_rfc3339()) {
            tracing::warn!("delivery could not put run {run_id} back in line: {e}");
        }
    }

    fn set_status(&self, run_id: &str, status: &str) {
        match self.engine.update_run_status(
            run_id,
            status,
            &now_rfc3339(),
            None,
            None,
            "delivery",
            None,
        ) {
            Ok(StatusWrite::Applied) => {}
            Ok(refused) => {
                tracing::warn!("delivery could not mark run {run_id} {status}: {refused:?}");
            }
            Err(e) => tracing::warn!("delivery could not mark run {run_id} {status}: {e}"),
        }
    }

    fn sent(&self, run: &Run, agent: &str, wd: bool, at: &str) {
        if let Some(ms) = rfc3339_ms(at) {
            self.state
                .lock()
                .unwrap()
                .sent_ms
                .insert(run.id.clone(), ms);
        }
        self.set_pane(&run.id, Some(agent));
        self.touch_signal(&run.id);
        let Some(corr) = wd.then(|| paseo::wd_corr(&run.task)).flatten() else {
            return;
        };
        if let Err(e) = self.engine.mark_task_delivered(corr, agent, at) {
            tracing::warn!("delivery could not record task {corr}'s leader: {e}");
        }
    }

    fn set_pane(&self, run_id: &str, agent: Option<&str>) {
        if let Err(e) = self.engine.set_run_pane(run_id, &pane(agent)) {
            tracing::warn!("delivery could not record run {run_id}'s leader: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paseo::fake::{Call, FakePaseo};
    use waggledance_core::domain::Project;
    use waggledance_core::repository::MAX_RUN_ATTEMPTS;
    use waggledance_core::{Config, SqliteStore};

    struct Rig {
        fake: Arc<FakePaseo>,
        engine: Arc<Engine>,
        delivery: Delivery,
        _dir: tempfile::TempDir,
    }

    fn homes_in(root: &std::path::Path) -> AgentHomes {
        let home = root.join("agent-homes");
        AgentHomes {
            claude: home.join("claude"),
            pi: home.join("pi"),
            codex: home.join("codex"),
            paseo: home.join("paseo"),
            opencode: home.join("opencode"),
        }
    }

    fn rig() -> Rig {
        rig_with(Config::default())
    }

    fn rig_with(config: Config) -> Rig {
        rig_on(SqliteStore::open_in_memory().unwrap(), config)
    }

    fn rig_on(store: SqliteStore, mut config: Config) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        config.paseo.enabled = Some(true);
        let engine = Arc::new(Engine::new(store, config));
        for id in ["proj-1", "proj-2"] {
            let root = dir.path().join(id);
            std::fs::create_dir_all(&root).unwrap();
            engine
                .store
                .upsert_project(&Project {
                    id: id.into(),
                    name: format!("{id}-name"),
                    root_path: root,
                    created_at: now_rfc3339(),
                    last_seen_at: now_rfc3339(),
                    orchestration_enabled: true,
                })
                .unwrap();
        }
        let fake = Arc::new(FakePaseo::default());
        let mut delivery = Delivery::new(
            fake.clone(),
            engine.clone(),
            dir.path().join("data"),
            Arc::default(),
        )
        .with_homes(homes_in(dir.path()));
        delivery.backoff = [Duration::ZERO; 4];
        delivery.permission_poll = Duration::from_millis(1);
        delivery.mode_settle = Duration::from_millis(10);
        delivery.mode_poll = Duration::from_millis(1);
        delivery.paseo_retry = Duration::ZERO;
        Rig {
            fake,
            engine,
            delivery,
            _dir: dir,
        }
    }

    impl Rig {
        fn queue(&self, project: &str, id: &str, task: &str, caller: Option<&str>) {
            self.queue_at(project, id, task, caller, "2026-10-14T14:00:00Z");
        }

        fn queue_at(&self, project: &str, id: &str, task: &str, caller: Option<&str>, at: &str) {
            let run = Run {
                id: id.into(),
                project_id: project.into(),
                pane_id: "paseo:pending".into(),
                preset_label: None,
                task: task.into(),
                baseline: at.into(),
                marker: String::new(),
                status: "queued".into(),
                created_at: at.into(),
                updated_at: at.into(),
            };
            self.engine
                .insert_run_with_request(&run, None, None, caller)
                .unwrap();
        }

        fn status(&self, id: &str) -> String {
            self.engine.get_run(id).unwrap().unwrap().status
        }

        fn transcript(&self, id: &str) -> String {
            self.engine
                .run_final_transcript(id)
                .unwrap()
                .unwrap_or_default()
        }

        async fn tick(&self) {
            let mut set = JoinSet::new();
            self.delivery.tick(&mut set).await;
            while let Some(r) = set.join_next().await {
                r.unwrap();
            }
        }

        async fn sweep_at(&self, now: time::OffsetDateTime) {
            self.delivery.sweep_leaders(now).await;
        }

        fn started_tasks(&self) -> Vec<String> {
            self.fake
                .calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Run(spec) => Some(unheld(&spec.task)),
                    _ => None,
                })
                .collect()
        }

        fn notices(&self) -> Vec<(String, String)> {
            self.fake
                .calls()
                .into_iter()
                .filter_map(|c| match c {
                    Call::Send(to, text) => Some((to, text)),
                    _ => None,
                })
                .collect()
        }

        fn notice_state(&self, id: &str) -> Option<String> {
            self.engine.run_notice_state(id).unwrap()
        }

        fn set_logs(&self, id: &str, logs: &str) {
            self.fake
                .state
                .lock()
                .unwrap()
                .logs
                .insert(id.into(), logs.into());
        }
    }

    #[tokio::test]
    async fn delivery_starts_one_leader_per_queued_run_in_the_same_tick() {
        let r = rig();
        root_workspace(&r);
        r.queue_at("proj-1", "run-a", "first", None, "2026-10-14T14:00:01Z");
        r.queue_at("proj-1", "run-b", "second", None, "2026-10-14T14:00:02Z");
        r.queue_at("proj-1", "run-c", "third", None, "2026-10-14T14:00:03Z");
        r.tick().await;
        let mut tasks: Vec<String> = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(unheld(&spec.task)),
                _ => None,
            })
            .collect();
        tasks.sort();
        assert_eq!(tasks, vec!["first", "second", "third"]);
        assert_eq!(
            (r.status("run-a"), r.status("run-b"), r.status("run-c")),
            ("done".into(), "done".into(), "done".into())
        );
        assert!(std::fs::metadata(paseo::delivery_heartbeat_path(&r.delivery.data_dir)).is_ok());
    }

    #[tokio::test]
    async fn delivery_serves_two_projects_in_the_same_tick() {
        let r = rig();
        r.fake.add_workspace(
            "wks-1",
            "local",
            &r.engine.get_project("proj-1").unwrap().unwrap().root_path,
        );
        r.fake.add_workspace(
            "wks-2",
            "local",
            &r.engine.get_project("proj-2").unwrap().unwrap().root_path,
        );
        r.queue("proj-1", "run-1", "one", None);
        r.queue("proj-2", "run-2", "two", None);
        r.tick().await;
        assert_eq!(
            (r.status("run-1"), r.status("run-2")),
            ("done".into(), "done".into())
        );
    }

    #[tokio::test]
    async fn delivery_never_sends_to_a_leader_that_existed_before_the_run() {
        let r = rig();
        root_workspace(&r);
        r.fake
            .add_run_leader("proj-1", "run-0", "idle-lead", "idle");
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        let run = r.engine.get_run("run-1").unwrap().unwrap();
        assert_ne!(run.pane_id, "paseo:idle-lead");
        assert!(r
            .fake
            .calls()
            .iter()
            .all(|c| !matches!(c, Call::Inspect(_))));
        assert!(
            !r.fake.archived(agent_of(&run)),
            "a done run keeps its leader"
        );
    }

    #[tokio::test]
    async fn a_run_whose_delivery_is_in_flight_is_not_delivered_twice() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "one", None);
        r.delivery
            .state
            .lock()
            .unwrap()
            .inflight
            .insert("run-1".into());
        r.tick().await;
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
        assert_eq!(r.status("run-1"), "queued");
    }

    #[tokio::test]
    async fn delivery_starts_a_missing_leader_with_the_task() {
        let r = rig();
        r.queue("proj-1", "run-1", "build it", None);
        r.fake.add_workspace(
            "wks",
            "local",
            &r.engine.get_project("proj-1").unwrap().unwrap().root_path,
        );
        r.tick().await;
        let runs: Vec<_> = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(unheld(&spec.task)),
                _ => None,
            })
            .collect();
        assert_eq!(runs, vec!["build it"]);
        let run = r.engine.get_run("run-1").unwrap().unwrap();
        assert_eq!(run.status, "done");
        assert_eq!(run.pane_id, "paseo:agent-1");
        assert!(r
            .transcript("run-1")
            .starts_with("[waggledance] leader started in Paseo workspace wks (lowest-id)"));
    }

    #[tokio::test]
    async fn a_started_leader_carries_its_role_run_and_corr_in_its_env() {
        let r = rig();
        root_workspace(&r);
        queue_origin(&r, "run-1", Some("t-abc:2"), None, None);
        r.tick().await;
        let env: Vec<_> = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec.env),
                _ => None,
            })
            .collect();
        assert_eq!(
            env,
            vec![vec![
                "WAGGLEDANCE_ROLE=leader".to_string(),
                "WAGGLEDANCE_RUN_ID=run-1".to_string(),
                "WAGGLEDANCE_CORR=t-abc".to_string()
            ]]
        );
    }

    fn root_workspace(r: &Rig) {
        r.fake.add_workspace(
            "wks",
            "local",
            &r.engine.get_project("proj-1").unwrap().unwrap().root_path,
        );
    }

    fn set_modes(r: &Rig) -> Vec<(String, String)> {
        r.fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::SetMode(id, mode) => Some((id, mode)),
                _ => None,
            })
            .collect()
    }

    fn agent_of(run: &Run) -> &str {
        run.pane_id
            .strip_prefix(orchestrate::PASEO_PANE_PREFIX)
            .unwrap_or_default()
    }

    fn at(r: &Rig, call: &Call) -> usize {
        r.fake
            .calls()
            .iter()
            .position(|c| c == call)
            .unwrap_or_else(|| panic!("{call:?} never called"))
    }

    fn write_settings(r: &Rig, project: &str, text: &str) {
        let root = r.engine.get_project(project).unwrap().unwrap().root_path;
        std::fs::write(root.join(".waggledance.toml"), text).unwrap();
    }

    fn started_spec(r: &Rig) -> Option<paseo::RunSpec> {
        r.fake.calls().into_iter().find_map(|c| match c {
            Call::Run(spec) => Some(spec),
            _ => None,
        })
    }

    fn pilot_config() -> Config {
        let mut config = Config::default();
        config.paseo.safe_mode_pilot = vec!["proj-1".into()];
        config
    }

    #[tokio::test]
    async fn a_pilot_project_starts_in_safe_mode_and_records_requested_and_effective() {
        let r = rig_with(pilot_config());
        root_workspace(&r);
        r.fake.script_modes("agent-1", &[Some("default")], false);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(started_spec(&r).unwrap().mode, "default");
        assert_eq!(
            r.engine.run_modes("run-1").unwrap(),
            (Some("default".into()), Some("default".into()))
        );
    }

    #[tokio::test]
    async fn a_pilot_run_records_the_safe_mode_asked_and_the_mode_paseo_reports_apart() {
        let mut config = pilot_config();
        config.paseo.safe_mode = "acceptEdits".into();
        let r = rig_with(config);
        root_workspace(&r);
        r.fake
            .script_modes("agent-1", &[Some("bypassPermissions")], true);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(started_spec(&r).unwrap().mode, "acceptEdits");
        assert_eq!(
            r.engine.run_modes("run-1").unwrap(),
            (Some("acceptEdits".into()), Some("bypassPermissions".into()))
        );
        let resp = crate::mcp::call_tool_on(
            &r.engine,
            "waggledance_runs",
            serde_json::json!({ "run_id": "run-1" }),
        );
        let row = &resp["result"]["structuredContent"]["runs"][0];
        assert_eq!(row["mode_requested"], "acceptEdits", "{resp}");
        assert_eq!(row["mode_effective"], "bypassPermissions", "{resp}");
    }

    #[tokio::test]
    async fn a_non_pilot_project_keeps_bypass_while_a_pilot_exists() {
        let r = rig_with(pilot_config());
        let root = r.engine.get_project("proj-2").unwrap().unwrap().root_path;
        r.fake.add_workspace("wks", "local", &root);
        r.fake
            .script_modes("agent-1", &[Some("bypassPermissions")], false);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-2", "run-2", "build it", None);
        r.tick().await;
        assert_eq!(started_spec(&r).unwrap().mode, "bypassPermissions");
        assert_eq!(
            r.engine.run_modes("run-2").unwrap(),
            (
                Some("bypassPermissions".into()),
                Some("bypassPermissions".into())
            )
        );
    }

    #[tokio::test]
    async fn a_leader_that_stays_in_another_mode_records_what_paseo_reports() {
        let r = rig();
        root_workspace(&r);
        r.fake.script_modes("agent-1", &[Some("default")], true);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(
            r.engine.run_modes("run-1").unwrap(),
            (Some("bypassPermissions".into()), Some("default".into()))
        );
    }

    #[tokio::test]
    async fn env_allow_filters_the_env_the_leader_is_started_with() {
        let r = rig();
        root_workspace(&r);
        write_settings(
            &r,
            "proj-1",
            "[permissions]\nenv_allow = [\"WAGGLEDANCE_RUN_ID\"]\n",
        );
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(started_spec(&r).unwrap().env, ["WAGGLEDANCE_RUN_ID=run-1"]);
    }

    #[tokio::test]
    async fn a_mode_outside_allowed_modes_never_starts_a_leader() {
        let r = rig();
        root_workspace(&r);
        write_settings(
            &r,
            "proj-1",
            "[permissions]\nallowed_modes = [\"default\"]\n",
        );
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert!(started_spec(&r).is_none());
        assert_eq!(r.status("run-1"), "lost");
        assert!(r.transcript("run-1").contains("allowed_modes [default]"));
    }

    #[tokio::test]
    async fn a_new_leader_still_in_the_wrong_mode_is_named_in_the_reply_and_the_run_ends_done() {
        let r = rig();
        root_workspace(&r);
        r.fake.script_modes("agent-1", &[Some("default")], true);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        let spec = r
            .fake
            .calls()
            .into_iter()
            .find_map(|c| match c {
                Call::Run(spec) => Some(spec),
                _ => None,
            })
            .unwrap();
        assert_eq!(spec.mode, "bypassPermissions");
        assert_eq!(
            set_modes(&r),
            [("agent-1".to_string(), "bypassPermissions".to_string())]
        );
        assert_eq!(r.status("run-1"), "done");
        assert_eq!(
            r.transcript("run-1"),
            "[waggledance] leader started in Paseo workspace wks (lowest-id)\n\
             [waggledance] leader agent-1 runs in mode default, asked bypassPermissions; \
             set it in Paseo\n\nbuilt"
        );
    }

    #[tokio::test]
    async fn a_new_leader_that_appears_late_is_repaired_while_its_first_turn_runs() {
        let r = rig();
        root_workspace(&r);
        {
            let mut s = r.fake.state.lock().unwrap();
            s.appear_after = Duration::from_millis(20);
            s.run_after = Duration::from_millis(200);
        }
        r.fake.script_modes("agent-1", &[Some("default")], false);
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        let set = Call::SetMode("agent-1".into(), "bypassPermissions".into());
        assert_eq!(set_modes(&r).len(), 1);
        assert!(at(&r, &set) < at(&r, &Call::RunDone("agent-1".into())));
        assert_eq!(r.status("run-1"), "done");
        assert!(!r.transcript("run-1").contains("runs in mode"));
    }

    #[tokio::test]
    async fn the_mode_check_reads_the_leader_started_for_that_run() {
        let r = rig();
        root_workspace(&r);
        r.fake
            .add_run_leader("proj-1", "run-0", "idle-lead", "idle");
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        let run = r.engine.get_run("run-1").unwrap().unwrap();
        let agent = agent_of(&run).to_string();
        assert_ne!(agent, "idle-lead");
        let calls = r.fake.calls();
        assert!(calls.contains(&Call::RunLeaders("proj-1".into(), "run-1".into())));
        assert!(calls.contains(&Call::RuntimeMode(agent.clone())));
        assert!(!calls.contains(&Call::RuntimeMode("idle-lead".into())));
        assert!(set_modes(&r).is_empty());
        assert_eq!(r.status("run-1"), "done");
        assert!(!r.fake.archived(&agent), "a done run keeps its leader");
    }

    #[tokio::test]
    async fn an_empty_global_mode_starts_without_a_mode_and_checks_nothing() {
        let mut config = Config::default();
        config.paseo.mode = String::new();
        let r = rig_with(config);
        root_workspace(&r);
        r.fake.add_workspace(
            "wks-2",
            "local",
            &r.engine.get_project("proj-2").unwrap().unwrap().root_path,
        );
        r.fake.script_modes("agent-1", &[Some("default")], true);
        r.fake.script_modes("agent-2", &[Some("default")], true);
        r.queue("proj-1", "run-1", "build it", None);
        r.queue("proj-2", "run-2", "two", None);
        r.tick().await;
        assert_eq!(
            (r.status("run-1"), r.status("run-2")),
            ("done".into(), "done".into())
        );
        assert!(r.fake.calls().iter().all(|c| match c {
            Call::Run(spec) => spec.mode.is_empty(),
            Call::RuntimeMode(_) | Call::SetMode(..) => false,
            _ => true,
        }));
    }

    #[tokio::test]
    async fn delivery_discovers_paseo_workspaces_when_it_starts() {
        let mut r = rig();
        r.delivery.bounds = Bounds {
            home: None,
            tmp: PathBuf::from("/nonexistent-tmp"),
        };
        let repo = std::fs::canonicalize(r._dir.path()).unwrap().join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        r.fake.add_workspace("wks_repo", "local", &repo);
        let task = tokio::spawn(r.delivery.clone().run());
        let mut found = false;
        for _ in 0..200 {
            found = r
                .engine
                .list_projects()
                .unwrap()
                .iter()
                .any(|p| p.root_path == repo);
            if found {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        task.abort();
        assert!(
            found,
            "the delivery task registers a Paseo workspace root at start"
        );
    }

    #[tokio::test]
    async fn delivery_marks_a_permission_blocked_then_done_once_idle() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "idle", false);
        r.fake.set_permissions("agent-1", &["Write"]);
        r.fake.push_turn_end(TurnEnd::Permission);
        r.fake.push_turn_end(TurnEnd::Other {
            status: "idle".into(),
            message: "Agent is idle.".into(),
        });
        r.queue("proj-1", "run-1", "one", Some("caller"));

        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        for _ in 0..200 {
            if r.status("run-1") == "blocked" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(r.status("run-1"), "blocked");
        let run = r.engine.get_run("run-1").unwrap().unwrap();
        let agent = agent_of(&run).to_string();
        r.set_logs(&agent, "[User] one\nwrote it\n");
        assert!(!r.fake.archived(&agent), "a blocked run keeps its leader");
        r.fake.set_permissions(&agent, &[]);
        while let Some(res) = set.join_next().await {
            res.unwrap();
        }
        assert_eq!(r.status("run-1"), "done");
        assert!(
            r.transcript("run-1").ends_with("wrote it"),
            "{}",
            r.transcript("run-1")
        );
        assert!(r.fake.calls().contains(&Call::Wait(agent.clone())));
        assert!(!r.fake.archived(&agent), "a done run keeps its leader");
        r.tick().await;
        let notices = r.notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(
            notices[0].1.contains("finished run run-1 (done)"),
            "the blocked notice is replaced by the newer done one: {notices:?}"
        );
        assert!(!notices[0].1.contains("waiting for a permission"));
        assert_eq!(r.notice_state("run-1").as_deref(), Some("sent"));
    }

    #[tokio::test]
    async fn an_unfinished_turn_waits_on_a_live_leader_and_is_lost_only_once_it_is_gone() {
        let r = rig();
        root_workspace(&r);
        r.fake.push_turn_end(TurnEnd::Other {
            status: "timeout".into(),
            message: "still running".into(),
        });
        r.queue_at("proj-1", "run-1", "one", None, "2026-10-14T14:00:01Z");
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        let first = leader_of(&r, "run-1");
        assert!(r.fake.calls().contains(&Call::Wait(first.clone())));
        assert!(!r.fake.archived(&first), "a done run keeps its leader");

        r.fake.state.lock().unwrap().gone_after_run = true;
        r.fake.push_turn_end(TurnEnd::Other {
            status: "timeout".into(),
            message: "still running".into(),
        });
        r.queue_at("proj-1", "run-2", "two", None, "2026-10-14T14:00:02Z");
        r.tick().await;
        assert_eq!(r.status("run-2"), "lost");
        let gone = leader_of(&r, "run-2");
        assert_ne!(first, gone, "each run has its own leader");
        assert!(
            r.transcript("run-2")
                .contains(&format!("the leader {gone} is gone without a result")),
            "{}",
            r.transcript("run-2")
        );
    }

    #[tokio::test]
    async fn a_wrapper_timeout_with_a_live_leader_is_not_lost_and_ends_on_the_leaders_turn_end() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller-1", "idle", false);
        r.fake.push_timeout();
        r.fake.push_timeout();
        r.set_logs("agent-2", "[User] build it\nmerged and released v2.82.0\n");
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        assert_eq!(r.status("run-1"), "done", "{}", r.transcript("run-1"));
        assert_eq!(leader_of(&r, "run-1"), "agent-2");
        let transcript = r.transcript("run-1");
        assert!(
            transcript.ends_with("merged and released v2.82.0"),
            "{transcript}"
        );
        assert!(!transcript.contains(MAY_STILL_FINISH), "{transcript}");
        let waits = r
            .fake
            .calls()
            .into_iter()
            .filter(|c| *c == Call::Wait("agent-2".into()))
            .count();
        assert_eq!(
            waits, 2,
            "the leader is waited on until its turn really ends"
        );
        r.tick().await;
        let notices = r.notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].1.contains("(done)"), "{notices:?}");

        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(
            r.started_tasks().len(),
            1,
            "the follow-up starts no second leader"
        );
        assert_eq!(
            send_waits(&r),
            vec![("agent-2".to_string(), "add a test".to_string())]
        );
    }

    #[tokio::test]
    async fn a_wrapper_timeout_whose_leader_is_gone_ends_lost_and_still_names_its_leader() {
        let r = rig();
        root_workspace(&r);
        r.fake.state.lock().unwrap().gone_after_run = true;
        r.fake.push_timeout();
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        assert_eq!(leader_of(&r, "run-1"), "agent-1");
        assert!(
            r.transcript("run-1").contains("agent-1"),
            "{}",
            r.transcript("run-1")
        );

        r.fake.state.lock().unwrap().gone_after_run = false;
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        let transcript = r.transcript("run-2");
        assert!(
            transcript.contains("follow-up of run run-1: its leader agent-1 was gone"),
            "{transcript}"
        );
        assert!(
            !transcript.contains("no leader was ever started"),
            "{transcript}"
        );
    }

    #[tokio::test]
    async fn a_done_run_whose_leader_left_no_reply_says_so() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        let transcript = r.transcript("run-1");
        assert!(transcript.contains(NO_REPLY), "{transcript}");
        assert!(transcript.contains("agent-1"), "{transcript}");
    }

    #[tokio::test]
    async fn delivery_requeues_a_pre_send_failure_and_loses_it_at_the_requeue_cap() {
        let r = rig();
        r.fake.state.lock().unwrap().workspaces_fail = true;
        r.queue("proj-1", "run-1", "one", Some("caller"));
        r.fake.add_leader("caller", "idle", false);
        for attempt in 1..=MAX_RUN_ATTEMPTS {
            r.tick().await;
            assert_eq!(r.status("run-1"), "queued");
            assert_eq!(r.engine.run_attempts("run-1").unwrap(), Some(attempt));
        }
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.reason.as_deref(), Some("requeue cap reached"));
        assert!(r.transcript("run-1").contains("`fake workspace` exited"));
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
        r.tick().await;
        let notices = r.notices();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].1.contains("(lost)"));
        assert_eq!(r.notice_state("run-1").as_deref(), Some("sent"));
    }

    #[tokio::test]
    async fn a_paseo_outage_leaves_queued_runs_queued_and_delivers_them_once_paseo_answers() {
        let r = rig();
        root_workspace(&r);
        r.fake.set_down(true);
        r.queue("proj-1", "run-1", "one", None);
        for _ in 0..=MAX_RUN_ATTEMPTS + 2 {
            r.tick().await;
            assert_eq!(r.status("run-1"), "queued");
        }
        assert_eq!(r.engine.run_attempts("run-1").unwrap().unwrap_or(0), 0);
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));

        r.fake.set_down(false);
        r.tick().await;
        assert_eq!(r.status("run-1"), "done", "{}", r.transcript("run-1"));
        assert_eq!(r.started_tasks(), vec!["one".to_string()]);
    }

    #[tokio::test]
    async fn an_in_flight_run_outlives_a_paseo_outage_and_ends_once_paseo_answers() {
        let r = rig();
        root_workspace(&r);
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(30);
        r.fake.push_turn_end(TurnEnd::Other {
            status: UNFINISHED.into(),
            message: "still running".into(),
        });
        r.queue("proj-1", "run-1", "one", None);
        let outage = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            r.fake.set_down(true);
            tokio::time::sleep(Duration::from_millis(150)).await;
            let inspects = r
                .fake
                .calls()
                .iter()
                .filter(|c| matches!(c, Call::Inspect(_)))
                .count();
            assert!(inspects > UNREAD_LIMIT as usize, "{inspects} inspects");
            assert_eq!(r.status("run-1"), "working");
            r.fake.set_down(false);
        };
        tokio::join!(r.tick(), outage);
        assert_eq!(r.status("run-1"), "done", "{}", r.transcript("run-1"));
    }

    #[tokio::test]
    async fn a_run_lost_at_the_requeue_cap_is_never_sent_once_the_workspace_recovers() {
        let r = rig();
        r.fake.state.lock().unwrap().workspaces_fail = true;
        r.queue("proj-1", "run-1", "one", None);
        for _ in 0..=MAX_RUN_ATTEMPTS {
            r.tick().await;
        }
        assert_eq!(r.status("run-1"), "lost");
        assert_eq!(
            r.engine.run_attempts("run-1").unwrap(),
            Some(MAX_RUN_ATTEMPTS)
        );
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.from_status.as_deref(), Some("working"));
        assert_eq!(last.to_status, "lost");
        assert_eq!(last.actor, "delivery");
        assert!(last.applied);
        assert_eq!(last.reason.as_deref(), Some("requeue cap reached"));
        r.fake.state.lock().unwrap().workspaces_fail = false;
        root_workspace(&r);
        r.tick().await;
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
    }

    #[tokio::test]
    async fn delivery_requeues_when_no_provider_is_available_and_never_runs() {
        let r = rig();
        r.fake.state.lock().unwrap().no_providers = true;
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(r.status("run-1"), "queued");
        assert_eq!(r.engine.run_attempts("run-1").unwrap(), Some(1));
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
    }

    fn routed(providers: &[(&str, f64)]) -> Config {
        let mut config = Config::default();
        config.routing.providers = providers
            .iter()
            .map(|(p, score)| waggledance_core::config::RouteProvider {
                provider: (*p).into(),
                score: *score,
                ..Default::default()
            })
            .collect();
        config
    }

    fn run_providers(r: &Rig) -> Vec<String> {
        r.fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec.provider),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn a_failing_first_provider_falls_back_to_the_next_in_policy_and_records_why() {
        let r = rig_with(routed(&[("codex", 1.0), ("claude", 1.0)]));
        root_workspace(&r);
        r.fake
            .state
            .lock()
            .unwrap()
            .failing_providers
            .insert("codex".into());
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(run_providers(&r), ["codex", "claude"]);
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("claude"));
        let reason = reason.unwrap();
        assert!(
            reason.contains("codex failed") && reason.contains("fell back to claude"),
            "{reason}"
        );
    }

    #[tokio::test]
    async fn fallback_never_leaves_the_policy_and_tries_each_provider_once() {
        let r = rig_with(routed(&[("codex", 1.0)]));
        root_workspace(&r);
        r.fake
            .state
            .lock()
            .unwrap()
            .failing_providers
            .insert("codex".into());
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(run_providers(&r), ["codex"]);
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("codex"));
        assert!(reason.unwrap().contains("no provider left in the policy"));
        assert_eq!(r.status("run-1"), "lost");
        let transcript = r.transcript("run-1");
        assert!(transcript.contains("codex is down"), "{transcript}");
    }

    #[tokio::test]
    async fn three_providers_each_reporting_failure_end_the_run_lost_naming_the_last() {
        let mut r = rig_with(routed(&[("codex", 3.0), ("claude", 2.0), ("gemini", 1.0)]));
        root_workspace(&r);
        r.delivery.paseo = Arc::new(ThreeOffered {
            inner: r.fake.clone(),
        });
        {
            let mut state = r.fake.state.lock().unwrap();
            for provider in ["codex", "claude", "gemini"] {
                state.failing_providers.insert(provider.into());
            }
        }
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        let tried = run_providers(&r);
        assert_eq!(tried, ["codex", "claude", "gemini"]);
        assert_eq!(r.status("run-1"), "lost");
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("gemini"));
        let reason = reason.unwrap();
        assert!(
            reason.contains("gemini failed to start the leader")
                && reason.ends_with("no provider left in the policy"),
            "{reason}"
        );
        assert!(
            reason.contains("fell back to claude") && reason.contains("fell back to gemini"),
            "{reason}"
        );
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.to_status, "lost");
        assert!(last.applied);
        r.tick().await;
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        assert_eq!(run_providers(&r), ["codex", "claude", "gemini"]);
        let transcript = r.transcript("run-1");
        assert!(transcript.contains("gemini is down"), "{transcript}");
    }

    struct SpawnDown {
        inner: Arc<FakePaseo>,
        attempts: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl Paseo for SpawnDown {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> paseo::Result<Vec<String>> {
            self.inner.run_leaders(project_id, run_id).await
        }
        async fn all_leaders(&self) -> paseo::Result<Vec<String>> {
            self.inner.all_leaders().await
        }
        async fn inspect(&self, id: &str) -> paseo::Result<paseo::AgentState> {
            self.inner.inspect(id).await
        }
        async fn children(&self, id: &str) -> paseo::Result<Vec<String>> {
            self.inner.children(id).await
        }
        async fn workspaces(&self) -> paseo::Result<Vec<paseo::Workspace>> {
            self.inner.workspaces().await
        }
        async fn providers(&self) -> paseo::Result<Vec<String>> {
            self.inner.providers().await
        }
        fn stored_workspaces(&self) -> Vec<paseo::StoredWorkspace> {
            self.inner.stored_workspaces()
        }
        async fn create_workspace(&self, path: &std::path::Path) -> paseo::Result<String> {
            self.inner.create_workspace(path).await
        }
        async fn run_and_wait(
            &self,
            _spec: &paseo::RunSpec,
            _timeout: Duration,
        ) -> paseo::Result<(String, TurnEnd)> {
            self.attempts
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(PaseoError::Spawn {
                binary: "fake".into(),
                message: "provider binary missing".into(),
            })
        }
        async fn send_and_wait(
            &self,
            id: &str,
            text: &str,
            timeout: Duration,
        ) -> paseo::Result<TurnEnd> {
            self.inner.send_and_wait(id, text, timeout).await
        }
        async fn send(&self, id: &str, text: &str) -> paseo::Result<()> {
            self.inner.send(id, text).await
        }
        async fn wait(&self, id: &str, timeout: Duration) -> paseo::Result<TurnEnd> {
            self.inner.wait(id, timeout).await
        }
        async fn logs_since(&self, id: &str, since: &str) -> paseo::Result<String> {
            self.inner.logs_since(id, since).await
        }
        async fn archive(&self, id: &str) -> paseo::Result<()> {
            self.inner.archive(id).await
        }
        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> paseo::Result<()> {
            self.inner.permit(id, req_id, allow).await
        }
        async fn permits(&self) -> paseo::Result<Vec<paseo::Permit>> {
            self.inner.permits().await
        }
        async fn runtime_mode(&self, id: &str) -> paseo::Result<Option<String>> {
            self.inner.runtime_mode(id).await
        }
        async fn set_mode(&self, id: &str, mode: &str) -> paseo::Result<()> {
            self.inner.set_mode(id, mode).await
        }
    }

    struct EndsAfterSetMode {
        inner: Arc<FakePaseo>,
        asked: tokio::sync::Notify,
    }

    #[async_trait::async_trait]
    impl Paseo for EndsAfterSetMode {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> paseo::Result<Vec<String>> {
            self.inner.run_leaders(project_id, run_id).await
        }
        async fn all_leaders(&self) -> paseo::Result<Vec<String>> {
            self.inner.all_leaders().await
        }
        async fn inspect(&self, id: &str) -> paseo::Result<paseo::AgentState> {
            self.inner.inspect(id).await
        }
        async fn children(&self, id: &str) -> paseo::Result<Vec<String>> {
            self.inner.children(id).await
        }
        async fn workspaces(&self) -> paseo::Result<Vec<paseo::Workspace>> {
            self.inner.workspaces().await
        }
        async fn providers(&self) -> paseo::Result<Vec<String>> {
            self.inner.providers().await
        }
        fn stored_workspaces(&self) -> Vec<paseo::StoredWorkspace> {
            self.inner.stored_workspaces()
        }
        async fn create_workspace(&self, path: &std::path::Path) -> paseo::Result<String> {
            self.inner.create_workspace(path).await
        }
        async fn run_and_wait(
            &self,
            spec: &paseo::RunSpec,
            timeout: Duration,
        ) -> paseo::Result<(String, TurnEnd)> {
            let ended = self.inner.run_and_wait(spec, timeout).await;
            self.asked.notified().await;
            ended
        }
        async fn send_and_wait(
            &self,
            id: &str,
            text: &str,
            timeout: Duration,
        ) -> paseo::Result<TurnEnd> {
            self.inner.send_and_wait(id, text, timeout).await
        }
        async fn send(&self, id: &str, text: &str) -> paseo::Result<()> {
            self.inner.send(id, text).await
        }
        async fn wait(&self, id: &str, timeout: Duration) -> paseo::Result<TurnEnd> {
            self.inner.wait(id, timeout).await
        }
        async fn logs_since(&self, id: &str, since: &str) -> paseo::Result<String> {
            self.inner.logs_since(id, since).await
        }
        async fn archive(&self, id: &str) -> paseo::Result<()> {
            self.inner.archive(id).await
        }
        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> paseo::Result<()> {
            self.inner.permit(id, req_id, allow).await
        }
        async fn permits(&self) -> paseo::Result<Vec<paseo::Permit>> {
            self.inner.permits().await
        }
        async fn runtime_mode(&self, id: &str) -> paseo::Result<Option<String>> {
            self.inner.runtime_mode(id).await
        }
        async fn set_mode(&self, id: &str, mode: &str) -> paseo::Result<()> {
            let set = self.inner.set_mode(id, mode).await;
            self.asked.notify_one();
            set
        }
    }

    struct ThreeOffered {
        inner: Arc<FakePaseo>,
    }

    #[async_trait::async_trait]
    impl Paseo for ThreeOffered {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> paseo::Result<Vec<String>> {
            self.inner.run_leaders(project_id, run_id).await
        }
        async fn all_leaders(&self) -> paseo::Result<Vec<String>> {
            self.inner.all_leaders().await
        }
        async fn inspect(&self, id: &str) -> paseo::Result<paseo::AgentState> {
            self.inner.inspect(id).await
        }
        async fn children(&self, id: &str) -> paseo::Result<Vec<String>> {
            self.inner.children(id).await
        }
        async fn workspaces(&self) -> paseo::Result<Vec<paseo::Workspace>> {
            self.inner.workspaces().await
        }
        async fn providers(&self) -> paseo::Result<Vec<String>> {
            let mut offered = self.inner.providers().await?;
            offered.push("gemini".into());
            Ok(offered)
        }
        fn stored_workspaces(&self) -> Vec<paseo::StoredWorkspace> {
            self.inner.stored_workspaces()
        }
        async fn create_workspace(&self, path: &std::path::Path) -> paseo::Result<String> {
            self.inner.create_workspace(path).await
        }
        async fn run_and_wait(
            &self,
            spec: &paseo::RunSpec,
            timeout: Duration,
        ) -> paseo::Result<(String, TurnEnd)> {
            self.inner.run_and_wait(spec, timeout).await
        }
        async fn send_and_wait(
            &self,
            id: &str,
            text: &str,
            timeout: Duration,
        ) -> paseo::Result<TurnEnd> {
            self.inner.send_and_wait(id, text, timeout).await
        }
        async fn send(&self, id: &str, text: &str) -> paseo::Result<()> {
            self.inner.send(id, text).await
        }
        async fn wait(&self, id: &str, timeout: Duration) -> paseo::Result<TurnEnd> {
            self.inner.wait(id, timeout).await
        }
        async fn logs_since(&self, id: &str, since: &str) -> paseo::Result<String> {
            self.inner.logs_since(id, since).await
        }
        async fn archive(&self, id: &str) -> paseo::Result<()> {
            self.inner.archive(id).await
        }
        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> paseo::Result<()> {
            self.inner.permit(id, req_id, allow).await
        }
        async fn permits(&self) -> paseo::Result<Vec<paseo::Permit>> {
            self.inner.permits().await
        }
        async fn runtime_mode(&self, id: &str) -> paseo::Result<Option<String>> {
            self.inner.runtime_mode(id).await
        }
        async fn set_mode(&self, id: &str, mode: &str) -> paseo::Result<()> {
            self.inner.set_mode(id, mode).await
        }
    }

    #[tokio::test]
    async fn a_run_that_ends_while_the_mode_check_settles_still_asks_for_the_mode_once() {
        let mut r = rig();
        root_workspace(&r);
        r.fake.script_modes("agent-1", &[Some("default")], true);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        let gated = Arc::new(EndsAfterSetMode {
            inner: r.fake.clone(),
            asked: tokio::sync::Notify::new(),
        });
        r.delivery.paseo = gated.clone();
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        assert_eq!(
            set_modes(&r),
            [("agent-1".to_string(), "bypassPermissions".to_string())]
        );
        assert_eq!(r.status("run-1"), "done");
        assert!(r
            .transcript("run-1")
            .contains("leader agent-1 runs in mode default, asked bypassPermissions"));
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum RunEnds {
        BeforeFound,
        AfterFound,
        AfterSetMode,
        InSecondSettle,
        AfterCheck,
    }

    struct EndsAt {
        inner: Arc<FakePaseo>,
        engine: Arc<Engine>,
        point: RunEnds,
        ended: std::sync::atomic::AtomicBool,
        parked: std::sync::atomic::AtomicBool,
        set_asked: std::sync::atomic::AtomicBool,
        reached: tokio::sync::Notify,
        released: tokio::sync::Notify,
    }

    impl EndsAt {
        fn new(r: &Rig, point: RunEnds) -> Arc<Self> {
            Arc::new(Self {
                inner: r.fake.clone(),
                engine: r.engine.clone(),
                point,
                ended: Default::default(),
                parked: Default::default(),
                set_asked: Default::default(),
                reached: tokio::sync::Notify::new(),
                released: tokio::sync::Notify::new(),
            })
        }

        async fn park_if(&self, point: RunEnds) {
            use std::sync::atomic::Ordering::SeqCst;
            if self.point == point && !self.parked.swap(true, SeqCst) {
                self.reached.notify_one();
                self.released.notified().await;
                assert!(self.ended.load(SeqCst));
            }
        }
    }

    #[async_trait::async_trait]
    impl Paseo for EndsAt {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> paseo::Result<Vec<String>> {
            if self.point == RunEnds::BeforeFound
                && !self.ended.load(std::sync::atomic::Ordering::SeqCst)
            {
                return Ok(Vec::new());
            }
            self.inner.run_leaders(project_id, run_id).await
        }
        async fn all_leaders(&self) -> paseo::Result<Vec<String>> {
            self.inner.all_leaders().await
        }
        async fn inspect(&self, id: &str) -> paseo::Result<paseo::AgentState> {
            self.inner.inspect(id).await
        }
        async fn children(&self, id: &str) -> paseo::Result<Vec<String>> {
            self.inner.children(id).await
        }
        async fn workspaces(&self) -> paseo::Result<Vec<paseo::Workspace>> {
            self.inner.workspaces().await
        }
        async fn providers(&self) -> paseo::Result<Vec<String>> {
            self.inner.providers().await
        }
        fn stored_workspaces(&self) -> Vec<paseo::StoredWorkspace> {
            self.inner.stored_workspaces()
        }
        async fn create_workspace(&self, path: &std::path::Path) -> paseo::Result<String> {
            self.inner.create_workspace(path).await
        }
        async fn run_and_wait(
            &self,
            spec: &paseo::RunSpec,
            timeout: Duration,
        ) -> paseo::Result<(String, TurnEnd)> {
            let ended = self.inner.run_and_wait(spec, timeout).await;
            match self.point {
                RunEnds::BeforeFound => {}
                RunEnds::AfterCheck => {
                    while self.engine.run_modes("run-1").unwrap().1.is_none() {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                }
                _ => self.reached.notified().await,
            }
            self.ended.store(true, std::sync::atomic::Ordering::SeqCst);
            self.released.notify_one();
            ended
        }
        async fn send_and_wait(
            &self,
            id: &str,
            text: &str,
            timeout: Duration,
        ) -> paseo::Result<TurnEnd> {
            self.inner.send_and_wait(id, text, timeout).await
        }
        async fn send(&self, id: &str, text: &str) -> paseo::Result<()> {
            self.inner.send(id, text).await
        }
        async fn wait(&self, id: &str, timeout: Duration) -> paseo::Result<TurnEnd> {
            self.inner.wait(id, timeout).await
        }
        async fn logs_since(&self, id: &str, since: &str) -> paseo::Result<String> {
            self.inner.logs_since(id, since).await
        }
        async fn archive(&self, id: &str) -> paseo::Result<()> {
            self.inner.archive(id).await
        }
        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> paseo::Result<()> {
            self.inner.permit(id, req_id, allow).await
        }
        async fn permits(&self) -> paseo::Result<Vec<paseo::Permit>> {
            self.inner.permits().await
        }
        async fn runtime_mode(&self, id: &str) -> paseo::Result<Option<String>> {
            let read = self.inner.runtime_mode(id).await;
            self.park_if(RunEnds::AfterFound).await;
            if self.set_asked.load(std::sync::atomic::Ordering::SeqCst) {
                self.park_if(RunEnds::InSecondSettle).await;
            }
            read
        }
        async fn set_mode(&self, id: &str, mode: &str) -> paseo::Result<()> {
            let set = self.inner.set_mode(id, mode).await;
            self.set_asked
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.park_if(RunEnds::AfterSetMode).await;
            set
        }
    }

    async fn mode_check_when_the_run_ends(point: RunEnds, stuck: bool) {
        let mut r = rig();
        root_workspace(&r);
        r.fake.script_modes("agent-1", &[Some("default")], stuck);
        r.set_logs("agent-1", "[User] build it\nbuilt\n");
        let gated = EndsAt::new(&r, point);
        r.delivery.paseo = gated.clone();
        r.queue("proj-1", "run-1", "build it", None);
        r.tick().await;
        let case = format!("{point:?} stuck={stuck}");
        assert_eq!(
            set_modes(&r),
            [("agent-1".to_string(), "bypassPermissions".to_string())],
            "{case}"
        );
        let calls = r.fake.calls();
        let asked = calls
            .iter()
            .position(|c| matches!(c, Call::SetMode(..)))
            .unwrap();
        let reads_after = calls[asked..]
            .iter()
            .filter(|c| matches!(c, Call::RuntimeMode(_)))
            .count();
        let effective = if stuck {
            "default"
        } else {
            "bypassPermissions"
        };
        assert_eq!(
            r.engine.run_modes("run-1").unwrap(),
            (
                Some("bypassPermissions".to_string()),
                Some(effective.to_string())
            ),
            "{case}"
        );
        if !stuck {
            assert_eq!(reads_after, 1, "{case}");
        }
        let line = "[waggledance] leader agent-1 runs in mode default, asked bypassPermissions; set it in Paseo";
        let transcript = r.transcript("run-1");
        assert_eq!(
            transcript.matches(line).count(),
            usize::from(stuck),
            "{case}: {transcript}"
        );
        assert_eq!(r.status("run-1"), "done", "{case}");
        assert!(
            gated.ended.load(std::sync::atomic::Ordering::SeqCst),
            "{case}"
        );
        if !matches!(point, RunEnds::BeforeFound | RunEnds::AfterCheck) {
            assert!(
                gated.parked.load(std::sync::atomic::Ordering::SeqCst),
                "{case}"
            );
        }
    }

    #[tokio::test]
    async fn a_run_ending_before_its_leader_is_found_checks_the_mode_once() {
        mode_check_when_the_run_ends(RunEnds::BeforeFound, true).await;
        mode_check_when_the_run_ends(RunEnds::BeforeFound, false).await;
    }

    #[tokio::test]
    async fn a_run_ending_once_its_leader_is_found_checks_the_mode_once() {
        mode_check_when_the_run_ends(RunEnds::AfterFound, true).await;
        mode_check_when_the_run_ends(RunEnds::AfterFound, false).await;
    }

    #[tokio::test]
    async fn a_run_ending_right_after_set_mode_checks_the_mode_once() {
        mode_check_when_the_run_ends(RunEnds::AfterSetMode, true).await;
        mode_check_when_the_run_ends(RunEnds::AfterSetMode, false).await;
    }

    #[tokio::test]
    async fn a_run_ending_during_the_second_settle_read_checks_the_mode_once() {
        mode_check_when_the_run_ends(RunEnds::InSecondSettle, true).await;
        mode_check_when_the_run_ends(RunEnds::InSecondSettle, false).await;
    }

    #[tokio::test]
    async fn a_run_ending_after_the_mode_check_checks_the_mode_once() {
        mode_check_when_the_run_ends(RunEnds::AfterCheck, true).await;
        mode_check_when_the_run_ends(RunEnds::AfterCheck, false).await;
    }

    #[tokio::test]
    async fn every_provider_failing_to_spawn_requeues_until_the_cap_then_loses_the_run() {
        let mut r = rig_with(routed(&[("codex", 1.0)]));
        root_workspace(&r);
        let down = Arc::new(SpawnDown {
            inner: r.fake.clone(),
            attempts: std::sync::atomic::AtomicUsize::new(0),
        });
        r.delivery.paseo = down.clone();
        r.queue("proj-1", "run-1", "one", None);
        for _ in 0..MAX_RUN_ATTEMPTS {
            r.tick().await;
            assert_eq!(r.status("run-1"), "queued");
        }
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        assert_eq!(
            down.attempts.load(std::sync::atomic::Ordering::SeqCst),
            MAX_RUN_ATTEMPTS as usize + 1
        );
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.to_status, "lost");
        assert_eq!(last.reason.as_deref(), Some("requeue cap reached"));
        let transcript = r.transcript("run-1");
        assert!(
            transcript.contains("provider binary missing"),
            "{transcript}"
        );
        let (_, route) = r.engine.run_route("run-1").unwrap();
        assert!(route.unwrap().contains("no provider left in the policy"));
    }

    #[tokio::test]
    async fn without_a_routing_section_the_provider_is_unchanged_and_no_fallback_is_recorded() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(run_providers(&r), ["claude"]);
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("claude"));
        assert_eq!(reason, None);
    }

    struct Offered {
        inner: Arc<FakePaseo>,
        list: Vec<String>,
        spawn_down: std::collections::HashSet<String>,
    }

    #[async_trait::async_trait]
    impl Paseo for Offered {
        async fn run_leaders(&self, project_id: &str, run_id: &str) -> paseo::Result<Vec<String>> {
            self.inner.run_leaders(project_id, run_id).await
        }
        async fn all_leaders(&self) -> paseo::Result<Vec<String>> {
            self.inner.all_leaders().await
        }
        async fn inspect(&self, id: &str) -> paseo::Result<paseo::AgentState> {
            self.inner.inspect(id).await
        }
        async fn children(&self, id: &str) -> paseo::Result<Vec<String>> {
            self.inner.children(id).await
        }
        async fn workspaces(&self) -> paseo::Result<Vec<paseo::Workspace>> {
            self.inner.workspaces().await
        }
        async fn providers(&self) -> paseo::Result<Vec<String>> {
            self.inner.providers().await?;
            Ok(self.list.clone())
        }
        fn stored_workspaces(&self) -> Vec<paseo::StoredWorkspace> {
            self.inner.stored_workspaces()
        }
        async fn create_workspace(&self, path: &std::path::Path) -> paseo::Result<String> {
            self.inner.create_workspace(path).await
        }
        async fn run_and_wait(
            &self,
            spec: &paseo::RunSpec,
            timeout: Duration,
        ) -> paseo::Result<(String, TurnEnd)> {
            if self.spawn_down.contains(&spec.provider) {
                self.inner
                    .state
                    .lock()
                    .unwrap()
                    .calls
                    .push(Call::Run(spec.clone()));
                return Err(PaseoError::Spawn {
                    binary: "fake".into(),
                    message: format!("{} binary missing", spec.provider),
                });
            }
            self.inner.run_and_wait(spec, timeout).await
        }
        async fn send_and_wait(
            &self,
            id: &str,
            text: &str,
            timeout: Duration,
        ) -> paseo::Result<TurnEnd> {
            self.inner.send_and_wait(id, text, timeout).await
        }
        async fn send(&self, id: &str, text: &str) -> paseo::Result<()> {
            self.inner.send(id, text).await
        }
        async fn wait(&self, id: &str, timeout: Duration) -> paseo::Result<TurnEnd> {
            self.inner.wait(id, timeout).await
        }
        async fn logs_since(&self, id: &str, since: &str) -> paseo::Result<String> {
            self.inner.logs_since(id, since).await
        }
        async fn archive(&self, id: &str) -> paseo::Result<()> {
            self.inner.archive(id).await
        }
        async fn permit(&self, id: &str, req_id: &str, allow: bool) -> paseo::Result<()> {
            self.inner.permit(id, req_id, allow).await
        }
        async fn permits(&self) -> paseo::Result<Vec<paseo::Permit>> {
            self.inner.permits().await
        }
        async fn runtime_mode(&self, id: &str) -> paseo::Result<Option<String>> {
            self.inner.runtime_mode(id).await
        }
        async fn set_mode(&self, id: &str, mode: &str) -> paseo::Result<()> {
            self.inner.set_mode(id, mode).await
        }
    }

    const OUTSIDER: &str = "outsider";

    fn bench_entry(
        name: &str,
        score: f64,
        order: Option<u32>,
        enabled: bool,
    ) -> waggledance_core::config::RouteProvider {
        waggledance_core::config::RouteProvider {
            provider: name.into(),
            order,
            score,
            enabled,
            ..Default::default()
        }
    }

    fn benchmark_policy() -> Vec<waggledance_core::config::RouteProvider> {
        vec![
            bench_entry("p90", 0.9, None, true),
            bench_entry("p70", 0.7, None, true),
            bench_entry("p50", 0.5, None, true),
            bench_entry("p20", 0.2, None, true),
        ]
    }

    fn expected_order(policy: &[waggledance_core::config::RouteProvider]) -> Vec<String> {
        let mut rows: Vec<(u64, f64, f64, usize, String)> = Vec::new();
        for (position, p) in policy.iter().enumerate() {
            if p.enabled {
                let rank = match p.order {
                    Some(order) => u64::from(order),
                    None => position as u64,
                };
                rows.push((
                    rank,
                    p.score,
                    p.cost_per_run_usd,
                    position,
                    p.provider.clone(),
                ));
            }
        }
        rows.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.partial_cmp(&a.1).unwrap())
                .then(a.2.partial_cmp(&b.2).unwrap())
                .then(a.3.cmp(&b.3))
        });
        rows.into_iter().map(|row| row.4).collect()
    }

    fn sandbox(
        home: &tempfile::TempDir,
        policy: Vec<waggledance_core::config::RouteProvider>,
        spawn_down: &[&str],
        turn_down: &[&str],
    ) -> Rig {
        let mut config = Config::default();
        config.routing.providers = policy.clone();
        let mut r = rig_on(SqliteStore::open(&db_of(home)).unwrap(), config);
        root_workspace(&r);
        let mut list: Vec<String> = policy.iter().map(|p| p.provider.clone()).collect();
        list.push(OUTSIDER.into());
        r.delivery.paseo = Arc::new(Offered {
            inner: r.fake.clone(),
            list,
            spawn_down: spawn_down.iter().map(|s| s.to_string()).collect(),
        });
        {
            let mut state = r.fake.state.lock().unwrap();
            for provider in turn_down {
                state.failing_providers.insert((*provider).into());
            }
        }
        r.queue_at("proj-1", "run-1", "one", None, &now_rfc3339());
        r
    }

    async fn picked_by_benchmark(
        policy: Vec<waggledance_core::config::RouteProvider>,
        expected: &[&str],
    ) {
        let derived = expected_order(&policy);
        assert_eq!(derived, expected, "policy table derivation");
        let (last, failing) = derived.split_last().unwrap();
        let failing: Vec<&str> = failing.iter().map(String::as_str).collect();
        let home = tempfile::tempdir().unwrap();
        let r = sandbox(&home, policy, &[], &failing);
        r.tick().await;
        assert_eq!(run_providers(&r), derived);
        assert_eq!(r.status("run-1"), "done");
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some(last.as_str()));
        let reason = reason.unwrap();
        for (failed, next) in derived.iter().zip(derived.iter().skip(1)) {
            assert!(
                reason.contains(&format!("{failed} failed to start the leader"))
                    && reason.contains(&format!("{failed} is down"))
                    && reason.contains(&format!("fell back to {next}")),
                "{reason}"
            );
        }
        assert!(!reason.contains(OUTSIDER), "{reason}");
    }

    #[tokio::test]
    async fn benchmark_without_an_order_listed_by_score_picks_descending_score() {
        picked_by_benchmark(benchmark_policy(), &["p90", "p70", "p50", "p20"]).await;
    }

    #[tokio::test]
    async fn benchmark_without_an_order_ranks_list_position_before_score() {
        let policy = vec![
            bench_entry("p20", 0.2, None, true),
            bench_entry("p70", 0.7, None, true),
            bench_entry("p90", 0.9, None, true),
            bench_entry("p50", 0.5, None, true),
        ];
        picked_by_benchmark(policy, &["p20", "p70", "p90", "p50"]).await;
    }

    #[tokio::test]
    async fn benchmark_a_set_order_overrides_score() {
        let policy = vec![
            bench_entry("p90", 0.9, Some(4), true),
            bench_entry("p70", 0.7, Some(3), true),
            bench_entry("p50", 0.5, Some(1), true),
            bench_entry("p20", 0.2, Some(2), true),
        ];
        picked_by_benchmark(policy, &["p50", "p20", "p70", "p90"]).await;
    }

    #[tokio::test]
    async fn benchmark_a_disabled_provider_is_skipped() {
        let mut policy = benchmark_policy();
        policy[1].enabled = false;
        picked_by_benchmark(policy, &["p90", "p50", "p20"]).await;
    }

    #[tokio::test]
    async fn first_provider_down_is_delivered_by_the_next_and_the_report_shows_both() {
        let home = tempfile::tempdir().unwrap();
        let r = sandbox(&home, benchmark_policy(), &["p90"], &[]);
        r.tick().await;
        assert_eq!(run_providers(&r), ["p90", "p70"]);
        assert_eq!(r.status("run-1"), "done");
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("p70"));
        let reason = reason.unwrap();
        assert!(
            reason.starts_with("p90 failed to start the leader")
                && reason.contains("p90 binary missing")
                && reason.contains("fell back to p70"),
            "{reason}"
        );
        let rows = r.engine.store.report_rows("2000-01-01T00:00:00Z").unwrap();
        let row = rows.iter().find(|row| row.id == "run-1").unwrap();
        assert_eq!(row.provider.as_deref(), Some("p70"));
        assert_eq!(row.fallback_reason.as_deref(), Some(reason.as_str()));
        let report = crate::report::build(&r.engine, 7, time::OffsetDateTime::now_utc()).unwrap();
        assert_eq!(
            report["total"]["providers"],
            serde_json::json!({ "p70": 1 })
        );
        assert_eq!(report["total"]["fallbacks"], 1);
    }

    #[tokio::test]
    async fn every_provider_down_tries_each_once_per_attempt_and_ends_lost_naming_the_last() {
        let home = tempfile::tempdir().unwrap();
        let all = ["p90", "p70", "p50", "p20"];
        let r = sandbox(&home, benchmark_policy(), &all, &[]);
        for attempt in 1..=MAX_RUN_ATTEMPTS {
            r.tick().await;
            assert_eq!(r.status("run-1"), "queued");
            let tried = run_providers(&r);
            assert_eq!(tried.len(), all.len() * attempt as usize);
            for round in tried.chunks(all.len()) {
                assert_eq!(round, all);
            }
        }
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        let tried = run_providers(&r);
        assert_eq!(tried.len(), all.len() * (MAX_RUN_ATTEMPTS as usize + 1));
        assert!(tried.iter().all(|p| all.contains(&p.as_str())));
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.reason.as_deref(), Some("requeue cap reached"));
        let (provider, reason) = r.engine.run_route("run-1").unwrap();
        assert_eq!(provider.as_deref(), Some("p20"));
        let reason = reason.unwrap();
        assert!(
            reason.contains("p20 failed to start the leader: ")
                && reason.contains("p20 binary missing")
                && reason.ends_with("no provider left in the policy")
                && !reason.contains(OUTSIDER),
            "{reason}"
        );
        let rows = r.engine.store.report_rows("2000-01-01T00:00:00Z").unwrap();
        let row = rows.iter().find(|row| row.id == "run-1").unwrap();
        assert_eq!(row.status, "lost");
        assert_eq!(row.provider.as_deref(), Some("p20"));
        assert_eq!(row.fallback_reason.as_deref(), Some(reason.as_str()));
    }

    #[tokio::test]
    async fn baseline_without_routing_keeps_the_configured_provider_and_reports_no_fallback() {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.queue_at("proj-1", "run-1", "one", None, &now_rfc3339());
        r.tick().await;
        assert_eq!(run_providers(&r), ["claude"]);
        assert_eq!(r.status("run-1"), "done");
        let rows = r.engine.store.report_rows("2000-01-01T00:00:00Z").unwrap();
        let row = rows.iter().find(|row| row.id == "run-1").unwrap();
        assert_eq!(row.provider.as_deref(), Some("claude"));
        assert_eq!(row.fallback_reason, None);
        let report = crate::report::build(&r.engine, 7, time::OffsetDateTime::now_utc()).unwrap();
        assert_eq!(
            report["total"]["providers"],
            serde_json::json!({ "claude": 1 })
        );
        assert_eq!(report["total"]["fallbacks"], 0);
    }

    fn record_verdict(r: &Rig, run: &str, verdict: &str) {
        r.engine
            .insert_run_result(&waggledance_core::domain::RunResultRow {
                run_id: Some(run.into()),
                request_id: Some(run.into()),
                project_id: "proj-1".into(),
                schema: Some("bee.result/v1".into()),
                digest: format!("d-{run}-{verdict}"),
                raw: "{}".into(),
                verification: verdict.into(),
                reasons: "[]".into(),
                bee_claim: None,
                received_at: "2026-12-18T00:00:00Z".into(),
                late: false,
            })
            .unwrap();
    }

    fn queue_after(r: &Rig, id: &str, deps: &[&str]) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "dependent".into(),
            baseline: "2026-10-14T14:00:00Z".into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: "2026-10-14T14:00:01Z".into(),
            updated_at: "2026-10-14T14:00:01Z".into(),
        };
        let deps: Vec<String> = deps.iter().map(|d| d.to_string()).collect();
        r.engine
            .insert_leader_run_after(
                &run,
                None,
                None,
                None,
                false,
                &waggledance_core::domain::LeaderRuntime::default(),
                &deps,
            )
            .unwrap();
    }

    #[tokio::test]
    async fn a_stored_unverified_verdict_holds_the_dependent_until_it_is_verified() {
        let r = rig();
        r.queue("proj-1", "run-dep", "first", None);
        r.engine.claim_queued_run("run-dep").unwrap();
        record_verdict(&r, "run-dep", "unverified");
        r.engine
            .update_run_status(
                "run-dep",
                "done",
                "2026-12-18T00:00:00Z",
                None,
                None,
                "test",
                None,
            )
            .unwrap();
        queue_after(&r, "run-next", &["run-dep"]);
        r.tick().await;
        assert_eq!(r.status("run-next"), "queued");
        assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
        record_verdict(&r, "run-dep", "verified");
        r.tick().await;
        assert_ne!(r.status("run-next"), "queued");
        assert!(r.fake.calls().iter().any(|c| matches!(c, Call::Run(_))));
    }

    #[tokio::test]
    async fn a_dependency_that_ends_badly_blocks_the_dependent_and_names_it() {
        for (end, verdict) in [
            ("lost", None),
            ("dismissed", None),
            ("timeout", None),
            ("done", Some("rejected")),
        ] {
            let r = rig();
            r.queue("proj-1", "run-dep", "first", None);
            r.engine.claim_queued_run("run-dep").unwrap();
            r.engine
                .update_run_status(
                    "run-dep",
                    end,
                    "2026-12-18T00:00:00Z",
                    None,
                    None,
                    "test",
                    None,
                )
                .unwrap();
            if let Some(v) = verdict {
                record_verdict(&r, "run-dep", v);
            }
            queue_after(&r, "run-next", &["run-dep"]);
            r.tick().await;
            assert_eq!(r.status("run-next"), "blocked", "{end} {verdict:?}");
            assert!(r.fake.calls().iter().all(|c| !matches!(c, Call::Run(_))));
            let transitions = r.engine.run_transitions("run-next").unwrap();
            let reason = transitions.last().and_then(|t| t.reason.clone()).unwrap();
            assert!(reason.contains("run-dep"), "{reason}");
        }
    }

    fn dispatch_after(
        r: &Rig,
        id: &str,
        request: &str,
        task: &str,
        deps: &[&str],
    ) -> Result<String, String> {
        let wanted: Vec<String> = deps.iter().map(|d| d.to_string()).collect();
        let resolved = r
            .engine
            .resolve_dependencies("proj-1", Some(request), &wanted)?;
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: task.into(),
            baseline: "2026-10-14T14:00:00Z".into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: "2026-10-14T14:00:01Z".into(),
            updated_at: "2026-10-14T14:00:01Z".into(),
        };
        r.engine
            .insert_leader_run_after(
                &run,
                Some(request),
                None,
                None,
                false,
                &waggledance_core::domain::LeaderRuntime::default(),
                &resolved,
            )
            .map_err(|e| e.to_string())
    }

    fn end_run(r: &Rig, id: &str, status: &str) {
        r.engine
            .update_run_status(id, status, "2026-12-18T00:00:00Z", None, None, "test", None)
            .unwrap();
    }

    fn ever_started(r: &Rig, task: &str) -> bool {
        r.started_tasks().iter().any(|t| t.contains(task))
    }

    fn proj_runs(r: &Rig) -> usize {
        r.engine.list_runs("proj-1", 1000).unwrap().len()
    }

    #[tokio::test]
    async fn a_chain_holds_b_queued_while_a_runs_and_releases_b_once_a_is_done_without_a_verdict() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a"]).unwrap();
        r.tick().await;
        assert!(ever_started(&r, "task-of-a"));
        assert!(!ever_started(&r, "task-of-b"));
        assert_eq!(r.status("run-b"), "queued");
        end_run(&r, "run-a", "done");
        r.tick().await;
        assert!(ever_started(&r, "task-of-b"));
        assert_ne!(r.status("run-b"), "queued");
        r.tick().await;
        assert_eq!(
            r.started_tasks()
                .iter()
                .filter(|t| t.contains("task-of-b"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn a_dependency_rejected_while_b_waits_blocks_b_with_a_reason_naming_a() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["run-a"]).unwrap();
        r.tick().await;
        assert_eq!(r.status("run-b"), "queued");
        end_run(&r, "run-a", "done");
        record_verdict(&r, "run-a", "rejected");
        r.tick().await;
        assert_eq!(r.status("run-b"), "blocked");
        let last = r.engine.run_transitions("run-b").unwrap().pop().unwrap();
        assert_eq!(last.to_status, "blocked");
        assert!(last.applied);
        assert_eq!(last.actor, "delivery");
        let reason = last.reason.unwrap();
        assert!(
            reason.contains("run-a") && reason.contains("rejected"),
            "{reason}"
        );
        r.tick().await;
        assert!(!ever_started(&r, "task-of-b"));
        assert_eq!(r.status("run-b"), "blocked");
    }

    #[tokio::test]
    async fn one_unverified_dependency_of_two_still_holds_the_run() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-c", "req-c", "task-of-c", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a", "run-c"]).unwrap();
        r.tick().await;
        end_run(&r, "run-a", "done");
        end_run(&r, "run-c", "done");
        record_verdict(&r, "run-a", "verified");
        record_verdict(&r, "run-c", "unverified");
        r.tick().await;
        assert_eq!(r.status("run-b"), "queued");
        assert!(!ever_started(&r, "task-of-b"));
        record_verdict(&r, "run-c", "verified");
        r.tick().await;
        assert!(ever_started(&r, "task-of-b"));
    }

    #[tokio::test]
    async fn a_self_dependency_is_refused_and_writes_no_run() {
        let r = rig();
        let before = proj_runs(&r);
        let refusal =
            dispatch_after(&r, "run-self", "req-self", "task-self", &["req-self"]).unwrap_err();
        assert!(refusal.contains("cycle"), "{refusal}");
        assert_eq!(proj_runs(&r), before);
        assert!(r.engine.get_run("run-self").unwrap().is_none());
        assert!(r.engine.run_dependencies("run-self").unwrap().is_empty());
    }

    #[tokio::test]
    async fn closing_an_a_b_a_cycle_by_replay_is_refused_writes_no_edge_and_a_still_runs() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a"]).unwrap();
        let before = proj_runs(&r);
        let refusal = dispatch_after(&r, "run-a2", "req-a", "task-of-a", &["req-b"]).unwrap_err();
        assert!(refusal.contains("cycle"), "{refusal}");
        assert_eq!(proj_runs(&r), before);
        assert!(r.engine.run_dependencies("run-a").unwrap().is_empty());
        assert!(r.engine.run_dependencies("run-a2").unwrap().is_empty());
        r.tick().await;
        assert!(ever_started(&r, "task-of-a"));
        assert!(!ever_started(&r, "task-of-b"));
    }

    #[tokio::test]
    async fn a_three_hop_a_b_c_a_cycle_closed_by_replay_is_refused() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a"]).unwrap();
        dispatch_after(&r, "run-c", "req-c", "task-of-c", &["req-b"]).unwrap();
        let before = proj_runs(&r);
        let refusal = dispatch_after(&r, "run-a2", "req-a", "task-of-a", &["req-c"]).unwrap_err();
        assert!(refusal.contains("cycle"), "{refusal}");
        assert_eq!(proj_runs(&r), before);
        assert!(r.engine.run_dependencies("run-a").unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_diamond_is_accepted_and_an_identical_replay_returns_the_existing_run() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a"]).unwrap();
        dispatch_after(&r, "run-c", "req-c", "task-of-c", &["req-a"]).unwrap();
        let joined =
            dispatch_after(&r, "run-d", "req-d", "task-of-d", &["req-b", "req-c"]).unwrap();
        assert_eq!(joined, "run-d");
        assert_eq!(r.engine.run_dependencies("run-d").unwrap().len(), 2);
        let before = proj_runs(&r);
        let again =
            dispatch_after(&r, "run-d2", "req-d", "task-of-d", &["req-b", "req-c"]).unwrap();
        assert_eq!(again, "run-d");
        assert_eq!(proj_runs(&r), before);
        assert_eq!(r.engine.run_dependencies("run-d").unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_replay_with_different_dependencies_returns_the_run_and_reports_them_ignored() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        dispatch_after(&r, "run-x", "req-x", "task-of-x", &[]).unwrap();
        dispatch_after(&r, "run-b", "req-b", "task-of-b", &["req-a"]).unwrap();
        let again =
            dispatch_after(&r, "run-b2", "req-b", "task-of-b", &["req-a", "req-x"]).unwrap();
        assert_eq!(again, "run-b");
        let resolved = r
            .engine
            .resolve_dependencies(
                "proj-1",
                Some("req-b"),
                &["req-a".to_string(), "req-x".to_string()],
            )
            .unwrap();
        assert_eq!(
            r.engine
                .ignored_replay_dependencies("run-b", &resolved)
                .unwrap(),
            vec!["run-x"]
        );
        let stored: Vec<String> = r
            .engine
            .run_dependencies("run-b")
            .unwrap()
            .into_iter()
            .map(|d| d.run_id)
            .collect();
        assert_eq!(stored, vec!["run-a"]);
    }

    #[tokio::test]
    async fn an_unknown_or_foreign_dependency_is_refused_and_writes_no_run() {
        let r = rig();
        r.queue("proj-2", "run-foreign", "elsewhere", None);
        let before = proj_runs(&r);
        for dep in ["no-such-run", "run-foreign"] {
            let refusal = dispatch_after(&r, "run-b", "req-b", "task-of-b", &[dep]).unwrap_err();
            assert!(refusal.contains(dep), "{refusal}");
        }
        assert_eq!(proj_runs(&r), before);
        assert!(r.engine.get_run("run-b").unwrap().is_none());
    }

    #[tokio::test]
    async fn the_same_request_id_dispatched_twice_is_one_run_sent_once() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        let first = dispatch_after(&r, "run-b", "req-b", "task-of-b", &["run-a"]).unwrap();
        let second = dispatch_after(&r, "run-b2", "req-b", "task-of-b", &[]).unwrap();
        assert_eq!(first, "run-b");
        assert_eq!(second, "run-b");
        assert!(r.engine.get_run("run-b2").unwrap().is_none());
        assert_eq!(r.engine.run_dependencies("run-b").unwrap().len(), 1);
        r.tick().await;
        assert!(!ever_started(&r, "task-of-b"));
        end_run(&r, "run-a", "done");
        record_verdict(&r, "run-a", "verified");
        r.tick().await;
        r.tick().await;
        assert_eq!(
            r.started_tasks()
                .iter()
                .filter(|t| t.contains("task-of-b"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn record_only_a_rejected_verdict_never_holds_or_blocks_a_run_without_dependencies() {
        let r = rig();
        dispatch_after(&r, "run-a", "req-a", "task-of-a", &[]).unwrap();
        r.tick().await;
        end_run(&r, "run-a", "done");
        let transitions = r.engine.run_transitions("run-a").unwrap().len();
        record_verdict(&r, "run-a", "rejected");
        assert_eq!(r.status("run-a"), "done");
        assert_eq!(
            r.engine.run_transitions("run-a").unwrap().len(),
            transitions
        );
        dispatch_after(&r, "run-free", "req-free", "task-free", &[]).unwrap();
        r.tick().await;
        assert!(ever_started(&r, "task-free"));
        assert_ne!(r.status("run-free"), "blocked");
    }

    #[tokio::test]
    async fn delivery_waits_out_the_backoff_before_a_retry() {
        let mut r = rig();
        r.delivery.backoff = [Duration::from_secs(600); 4];
        r.fake.state.lock().unwrap().workspaces_fail = true;
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        r.tick().await;
        assert_eq!(r.engine.run_attempts("run-1").unwrap(), Some(1));
    }

    #[tokio::test]
    async fn delivery_restart_requeues_unsent_runs_and_keeps_watching_sent_ones_without_resending()
    {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("running-lead", "running", false);
        r.fake.add_leader("caller", "idle", false);
        r.queue_at("proj-1", "run-pending", "one", None, &now_rfc3339());
        r.queue_at(
            "proj-1",
            "run-sent",
            "two",
            Some("caller"),
            "2026-10-14T14:00:02Z",
        );
        r.engine.claim_queued_run("run-pending").unwrap();
        r.engine.claim_queued_run("run-sent").unwrap();
        r.engine
            .set_run_pane("run-sent", "paseo:running-lead")
            .unwrap();

        r.tick().await;
        assert_eq!(r.status("run-pending"), "done");
        assert_eq!(r.status("run-sent"), "done");
        assert!(r.fake.calls().contains(&Call::Wait("running-lead".into())));
        assert!(r.fake.calls().iter().all(|c| !matches!(
            c,
            Call::SendAndWait(id, _) if id == "running-lead"
        )));
        assert!(r.fake.calls().iter().all(|c| !matches!(
            c,
            Call::RunDone(id) if id == "running-lead"
        )));
        assert!(!r.fake.archived("running-lead"));
        r.tick().await;
        assert_eq!(r.notices().len(), 1);
        assert_eq!(r.notice_state("run-sent").as_deref(), Some("sent"));
    }

    #[tokio::test]
    async fn delivery_notifies_a_caller_once_and_only_while_idle() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "running", false);
        r.queue("proj-1", "run-1", "one", Some("caller"));
        r.tick().await;
        r.tick().await;
        assert!(r.notices().is_empty());
        r.fake.set_status("caller", "idle");
        r.tick().await;
        r.tick().await;
        assert_eq!(
            r.notices(),
            vec![(
                "caller".to_string(),
                "[waggledance] proj-1-name leader finished run run-1 (done) — informational, \
                 no action needed; read it with waggledance_await {\"run_id\": \"run-1\"}."
                    .to_string()
            )]
        );
    }

    #[tokio::test]
    async fn delivery_never_notifies_the_leader_about_its_own_run() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "one", Some("lead"));
        r.tick().await;
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        assert!(r.notices().is_empty());
    }

    #[tokio::test]
    async fn delivery_enqueues_terminal_states_on_the_notify_path() {
        let r = rig();
        let store = Arc::new(NotifyStore::open_in_memory().unwrap());
        *r.delivery.notify.lock().unwrap() = Some(store.clone());
        root_workspace(&r);
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        let kinds: Vec<String> = store
            .undelivered()
            .unwrap()
            .into_iter()
            .map(|n| n.kind)
            .collect();
        assert_eq!(kinds, vec!["done"]);
    }

    #[tokio::test]
    async fn a_pending_notice_survives_a_restart_and_sends_on_the_first_idle_tick() {
        let mut r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "running", false);
        r.queue("proj-1", "run-1", "one", Some("caller"));
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        assert_eq!(r.notice_state("run-1").as_deref(), Some("pending"));
        assert!(r.notices().is_empty());

        let dir = r.delivery.data_dir.clone();
        r.delivery = Delivery::new(r.fake.clone(), r.engine.clone(), dir, Arc::default());
        r.fake.set_status("caller", "idle");
        r.tick().await;
        assert_eq!(
            r.notices().len(),
            1,
            "the restarted delivery sends the stored notice"
        );
        assert!(r.notices()[0].1.contains("finished run run-1 (done)"));
        assert_eq!(r.notice_state("run-1").as_deref(), Some("sent"));
    }

    #[tokio::test]
    async fn an_expired_notice_is_dropped_and_never_sent() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "idle", false);
        r.queue("proj-1", "run-1", "one", Some("caller"));
        r.engine
            .finish_run(
                "run-1",
                "done",
                "2026-10-16T11:00:00Z",
                Some("the reply"),
                Some(("a stale notice", "2020-01-01T00:00:00Z")),
                "test",
                None,
            )
            .unwrap();
        r.tick().await;
        assert!(
            r.notices().is_empty(),
            "an expired notice is never delivered"
        );
        assert_eq!(r.notice_state("run-1").as_deref(), Some("dropped"));
    }

    fn inbox(engine: &Engine) -> Vec<waggledance_core::domain::InboxMessage> {
        let mut got = Vec::new();
        while let Some(m) = engine.next_inbox_message("wd").unwrap() {
            engine.ack_inbox_message(m.seq, &now_rfc3339()).unwrap();
            got.push(m);
        }
        got
    }

    #[tokio::test]
    async fn a_wd_run_starts_a_via_wd_leader_and_never_uses_a_plain_one() {
        let r = rig();
        r.fake.add_leader("plain", "idle", false);
        root_workspace(&r);
        let task = paseo::wd_task("corr-1", "build it");
        r.queue("proj-1", "run-1", &task, Some(paseo::WD_CALLER));
        r.tick().await;
        let labels: Vec<Vec<String>> = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec.labels),
                _ => None,
            })
            .collect();
        assert_eq!(labels.len(), 1, "{labels:?}");
        assert!(labels[0].iter().any(|l| l == paseo::WD_LABEL));
        assert!(r
            .fake
            .calls()
            .iter()
            .all(|c| !matches!(c, Call::Inspect(_))));
        assert!(r.fake.calls().iter().all(|c| !matches!(
            c,
            Call::RunDone(id) if id == "plain"
        )));
        assert_eq!(r.status("run-1"), "done");
        let agent = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        assert!(!r.fake.archived(&agent), "a wd run keeps its leader");
        assert!(inbox(&r.engine).is_empty());
        r.tick().await;
        assert!(r.notices().is_empty());
    }

    #[tokio::test]
    async fn delivering_a_wd_run_records_its_leader_and_clears_the_nudge_marks() {
        let r = rig();
        root_workspace(&r);
        r.engine
            .insert_task("corr-4", "proj-1", "2026-10-14T13:00:00Z")
            .unwrap();
        r.engine
            .set_task_nudged("corr-4", "2026-10-14T13:10:00Z")
            .unwrap();
        r.engine
            .set_task_progress_sent("corr-4", "2026-10-14T13:20:00Z")
            .unwrap();
        let before = now_rfc3339();
        let task = paseo::wd_task("corr-4", "one");
        r.queue("proj-1", "run-1", &task, Some(paseo::WD_CALLER));
        r.tick().await;
        assert_eq!(r.started_tasks(), vec![task]);
        let delivered_to = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        let t = r.engine.get_task("corr-4").unwrap().unwrap();
        assert_eq!(t.leader_id.as_deref(), Some(delivered_to.as_str()));
        assert!(
            !r.fake.archived(&delivered_to),
            "a wd run keeps its leader for reply and redo"
        );
        let delivered = t.last_delivered_at.unwrap();
        assert!(delivered >= before, "{delivered} < {before}");
        assert_eq!(t.changed_at, delivered);
        assert_eq!((t.nudged_at, t.progress_sent_at), (None, None));
    }

    #[tokio::test]
    async fn delivering_a_non_wd_run_touches_no_task() {
        let r = rig();
        root_workspace(&r);
        r.engine
            .insert_task("corr-5", "proj-1", "2026-10-14T13:00:00Z")
            .unwrap();
        r.queue("proj-1", "run-1", &paseo::wd_task("corr-5", "one"), None);
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        let t = r.engine.get_task("corr-5").unwrap().unwrap();
        assert_eq!((t.leader_id, t.last_delivered_at), (None, None));
        assert_eq!(t.changed_at, "2026-10-14T13:00:00Z");
    }

    fn hand_off(r: &Rig, id: &str, corr: &str, text: &str) -> String {
        let task = paseo::wd_task(corr, text);
        r.engine
            .insert_task(corr, "proj-1", "2026-10-14T13:00:00Z")
            .unwrap();
        r.queue("proj-1", id, &task, Some(paseo::WD_CALLER));
        r.engine.set_run_request(id, corr).unwrap();
        id.to_string()
    }

    fn follow_up(r: &Rig, id: &str, corr: &str, n: usize, text: &str) {
        let task = paseo::wd_task(corr, &format!("Reply from the user:\n{text}"));
        r.queue("proj-1", id, &task, Some(paseo::WD_CALLER));
        r.engine
            .set_run_request(id, &format!("{corr}:{n}"))
            .unwrap();
    }

    fn unheld(text: &str) -> String {
        let tail = format!("\n\n{}", paseo::HOLD_LINE);
        text.strip_suffix(&tail).unwrap_or(text).to_string()
    }

    fn send_waits(r: &Rig) -> Vec<(String, String)> {
        r.fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::SendAndWait(id, text) => Some((id, unheld(&text))),
                _ => None,
            })
            .collect()
    }

    fn queue_follow(r: &Rig, id: &str, of: &str, text: &str, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: text.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, Some("caller-1"), Some(of), false)
            .unwrap();
    }

    fn leader_of(r: &Rig, id: &str) -> String {
        agent_of(&r.engine.get_run(id).unwrap().unwrap()).to_string()
    }

    #[tokio::test]
    async fn a_follow_up_of_goes_to_the_idle_leader_of_the_run_it_names() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.started_tasks(), vec!["build it".to_string()]);
        assert_eq!(
            send_waits(&r),
            vec![(leader.clone(), "add a test".to_string())]
        );
        assert_eq!(r.status("run-2"), "done");
        assert_eq!(leader_of(&r, "run-2"), leader);
        assert!(!r.fake.archived(&leader));
    }

    fn labelled_follow(r: &Rig, id: &str, of: &str, text: &str, label: &str) {
        let at = "2026-10-14T14:00:05Z";
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: Some(label.into()),
            task: text.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, Some("caller-1"), Some(of), false)
            .unwrap();
    }

    fn criteria(ids: &[&str]) -> waggledance_core::domain::RunExpectation {
        waggledance_core::domain::RunExpectation {
            expected_revision: None,
            criteria: Some(ids.iter().map(|c| c.to_string()).collect()),
        }
    }

    #[tokio::test]
    async fn a_live_leader_follow_up_records_resume_and_an_archived_one_records_recover() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        let (kind, reason) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "resume");
        assert!(reason.contains("run-1"), "{reason}");
        r.fake.archive(&leader).await.unwrap();
        queue_follow(&r, "run-3", "run-2", "more", "2026-10-14T14:00:10Z");
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-3").unwrap().unwrap();
        assert_eq!(kind, "recover");
        assert!(r.engine.run_continuation("run-1").unwrap().is_some());
    }

    #[tokio::test]
    async fn a_reviewer_follow_up_of_a_live_leader_gets_a_fresh_session() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        labelled_follow(&r, "run-2", "run-1", "review it", "reviewer");
        r.tick().await;
        assert!(
            send_waits(&r).is_empty(),
            "a reviewer never joins a live session"
        );
        assert_eq!(r.started_tasks().len(), 2);
        assert_ne!(leader_of(&r, "run-2"), leader);
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "fresh");
    }

    #[tokio::test]
    async fn criteria_survive_a_recover_and_a_handoff_continuation() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.engine
            .set_run_expectation("run-1", &criteria(&["C1", "C2"]))
            .unwrap();
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.archive(&old).await.unwrap();
        queue_follow(&r, "run-2", "run-1", "again", "2026-10-14T14:00:05Z");
        r.tick().await;
        let kept = r.engine.run_expectation("run-2").unwrap();
        assert_eq!(kept.criteria, criteria(&["C1", "C2"]).criteria);
        let started = r.started_tasks();
        assert!(
            started
                .last()
                .unwrap()
                .contains("criteria to report on: C1, C2"),
            "{started:?}"
        );

        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.engine
            .set_run_expectation("run-1", &criteria(&["C1", "C2"]))
            .unwrap();
        r.tick().await;
        let run = Run {
            id: "run-2".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "take over".into(),
            baseline: "2026-10-14T14:00:05Z".into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: "2026-10-14T14:00:05Z".into(),
            updated_at: "2026-10-14T14:00:05Z".into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, Some("caller-1"), Some("run-1"), true)
            .unwrap();
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "handoff");
        assert_eq!(
            r.engine.run_expectation("run-2").unwrap().criteria,
            criteria(&["C1", "C2"]).criteria
        );
        assert!(r.started_tasks().last().unwrap().contains("C1, C2"));
    }

    #[tokio::test]
    async fn an_interrupted_run_whose_leader_lives_resumes_in_that_leader() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("agent-7", "idle", false);
        let at = "2026-10-14T14:00:00Z";
        let interrupted = Run {
            id: "run-1".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:agent-7".into(),
            preset_label: None,
            task: "build it".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "timeout".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&interrupted, None, None, Some("caller-1"))
            .unwrap();
        let leader = leader_of(&r, "run-1");
        queue_follow(&r, "run-2", "run-1", "go on", "2026-10-14T14:00:05Z");
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "resume");
        assert!(r.started_tasks().is_empty(), "no new leader");
        assert_eq!(send_waits(&r), vec![(leader.clone(), "go on".to_string())]);
        assert_eq!(leader_of(&r, "run-2"), leader);
    }

    #[tokio::test]
    async fn a_steer_to_a_leader_mid_task_waits_and_lands_as_a_steer() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "running");
        let note = paseo::steer_task("new leader run-9 works nearby");
        queue_follow(&r, "run-2", "run-1", &note, "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.status("run-2"), "queued");
        r.fake.set_status(&leader, "idle");
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "steer");
        assert_eq!(r.started_tasks().len(), 1, "a steer never opens a leader");
        assert_eq!(leader_of(&r, "run-2"), leader);
    }

    #[tokio::test]
    async fn a_dead_session_with_unfinished_criteria_recovers_with_the_same_criteria() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.engine
            .set_run_expectation("run-1", &criteria(&["AC-1", "AC-2", "AC-3"]))
            .unwrap();
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.archive(&old).await.unwrap();
        queue_follow(&r, "run-2", "run-1", "finish it", "2026-10-14T14:00:05Z");
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert!(kind == "recover" || kind == "handoff", "{kind}");
        assert_eq!(
            r.engine.run_expectation("run-2").unwrap().criteria,
            criteria(&["AC-1", "AC-2", "AC-3"]).criteria
        );
        let sent = r.started_tasks().last().unwrap().clone();
        for id in ["AC-1", "AC-2", "AC-3"] {
            assert!(sent.contains(id), "{id} missing from {sent}");
        }
        assert_ne!(leader_of(&r, "run-2"), old);
    }

    #[tokio::test]
    async fn a_fresh_reviewer_session_carries_every_criterion_of_the_original_request() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        let ids = ["AC-1", "AC-2", "AC-3", "AC-4"];
        r.engine
            .set_run_expectation("run-1", &criteria(&ids))
            .unwrap();
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        labelled_follow(&r, "run-2", "run-1", "review it", "reviewer");
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "fresh");
        assert_ne!(leader_of(&r, "run-2"), leader);
        assert_eq!(
            r.engine.run_expectation("run-2").unwrap().criteria,
            criteria(&ids).criteria
        );
        let sent = r.started_tasks().last().unwrap().clone();
        for id in ids {
            assert!(sent.contains(id), "{id} missing from {sent}");
        }
    }

    #[tokio::test]
    async fn a_fresh_run_sends_every_criterion_of_its_own_request() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        let ids = ["AC-1", "AC-2", "AC-3"];
        r.engine
            .set_run_expectation("run-1", &criteria(&ids))
            .unwrap();
        r.tick().await;
        let (kind, _) = r.engine.run_continuation("run-1").unwrap().unwrap();
        assert_eq!(kind, "fresh");
        let sent = r.started_tasks().last().unwrap().clone();
        for id in ids {
            assert!(sent.contains(id), "{id} missing from {sent}");
        }
    }

    #[tokio::test]
    async fn a_follow_up_of_a_running_leader_waits_queued_and_sends_once_idle() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "running");
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        assert!(send_waits(&r).is_empty(), "no send into a running turn");
        assert_eq!(r.status("run-2"), "queued");
        assert_eq!(r.started_tasks().len(), 1, "no second leader");
        r.fake.set_status(&leader, "idle");
        r.tick().await;
        assert_eq!(send_waits(&r).len(), 1);
        assert_eq!(r.status("run-2"), "done");
        assert_eq!(r.started_tasks().len(), 1);
    }

    #[tokio::test]
    async fn a_follow_up_of_an_archived_leader_starts_one_with_only_the_new_request() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.archive(&old).await.unwrap();
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started.len(), 2, "{started:?}");
        assert!(started[1].starts_with("add a test\n\n[waggledance takeover] This is run run-2."));
        assert!(!started[1].contains("build it"), "{}", started[1]);
        assert!(send_waits(&r).is_empty());
        let fresh = leader_of(&r, "run-2");
        assert_ne!(fresh, old);
        assert_eq!(r.status("run-2"), "done");
        let transcript = r.transcript("run-2");
        assert!(
            transcript.contains(&format!(
                "follow-up of run run-1: its leader {old} was gone"
            )),
            "{transcript}"
        );
    }

    #[tokio::test]
    async fn a_steer_to_an_archived_leader_ends_lost_and_starts_no_leader() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.archive(&old).await.unwrap();
        let note = paseo::steer_task("new leader run-9 works nearby");
        queue_follow(&r, "run-2", "run-1", &note, "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.started_tasks(), vec!["build it"]);
        assert!(send_waits(&r).is_empty());
        assert_eq!(r.status("run-2"), "lost");
        let transcript = r.transcript("run-2");
        assert!(
            transcript.contains("steer note for run run-1 not delivered"),
            "{transcript}"
        );
    }

    #[tokio::test]
    async fn a_steer_to_an_idle_leader_is_sent_to_it() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        let note = paseo::steer_task("new leader run-9 works nearby");
        queue_follow(&r, "run-2", "run-1", &note, "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.started_tasks(), vec!["build it"]);
        assert_eq!(leader_of(&r, "run-2"), leader);
        assert_eq!(r.status("run-2"), "done");
    }

    #[tokio::test]
    async fn a_chain_of_follow_ups_follows_the_newest_leader() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let first = leader_of(&r, "run-1");
        r.fake.archive(&first).await.unwrap();
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        let second = leader_of(&r, "run-2");
        assert_ne!(second, first);
        r.fake.set_status(&second, "idle");
        queue_follow(&r, "run-3", "run-1", "and a doc", "2026-10-14T14:00:09Z");
        r.tick().await;
        assert_eq!(r.status("run-3"), "done");
        r.fake.set_status(&second, "idle");
        queue_follow(
            &r,
            "run-4",
            "run-2",
            "and a changelog",
            "2026-10-14T14:00:10Z",
        );
        r.tick().await;
        assert_eq!(r.status("run-4"), "done");
        assert_eq!(
            send_waits(&r),
            vec![
                (second.clone(), "and a doc".to_string()),
                (second.clone(), "and a changelog".to_string())
            ]
        );
        assert_eq!(r.started_tasks().len(), 2);
        assert_eq!(leader_of(&r, "run-4"), second);
    }

    #[tokio::test]
    async fn a_follow_up_waits_while_an_earlier_run_of_its_family_is_still_open() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.engine
            .update_run_status("run-2", "working", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        queue_follow(&r, "run-3", "run-2", "and a doc", "2026-10-14T14:00:09Z");
        r.tick().await;
        assert_eq!(r.status("run-3"), "queued");
        assert!(send_waits(&r).is_empty(), "no send while run-2 is open");
        r.engine
            .finish_run(
                "run-2",
                "done",
                &now_rfc3339(),
                Some("ok"),
                None,
                "test",
                None,
            )
            .unwrap();
        r.tick().await;
        assert_eq!(r.status("run-3"), "done");
        assert_eq!(send_waits(&r), vec![(leader, "and a doc".to_string())]);
    }

    #[tokio::test]
    async fn a_follow_up_of_a_run_whose_leader_never_started_sends_only_its_own_request() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.engine
            .finish_run(
                "run-1",
                "lost",
                &now_rfc3339(),
                Some("never sent"),
                None,
                "test",
                None,
            )
            .unwrap();
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started.len(), 1, "{started:?}");
        assert!(started[0].starts_with("add a test\n\n[waggledance takeover]"));
        assert!(started[0].contains("run run-1: status lost"));
        assert!(!started[0].contains("build it"), "{}", started[0]);
        assert!(r
            .transcript("run-2")
            .contains("no leader was ever started for it"));
    }

    #[tokio::test]
    async fn a_fresh_leader_taking_over_reports_only_its_reply() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.engine
            .finish_run(
                "run-1",
                "lost",
                &now_rfc3339(),
                Some("never sent"),
                None,
                "test",
                None,
            )
            .unwrap();
        r.set_logs(
            "agent-1",
            &format!(
                "[User] add a test\n\n[waggledance takeover] facts\n\n{}\nadded the test\n",
                paseo::HOLD_LINE
            ),
        );
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.status("run-2"), "done");
        let transcript = r.transcript("run-2");
        assert!(transcript.ends_with("\n\nadded the test"), "{transcript}");
    }

    #[test]
    fn a_later_multi_line_owner_message_stays_out_of_the_reply() {
        let ours = paseo::with_hold_line("fix it\n\nkeep the limit");
        let later = format!("push main\nrelease v3\n\n{}", paseo::HOLD_LINE);
        let doc = serde_json::json!({ "items": [
            { "type": "user_message", "text": "fix it\n\nkeep the limit" },
            { "type": "assistant_message", "text": "an older answer" },
            { "type": "user_message", "text": ours },
            { "type": "assistant_message", "text": "first line\n\nsecond line" },
            { "type": "user_message", "text": later },
            { "type": "assistant_message", "text": "the log said [User] fix it" },
        ]});
        let logs = paseo::marked_logs(&doc.to_string()).unwrap();
        let want = "first line\nsecond line\nthe log said [User] fix it";
        assert_eq!(leader_reply(&logs, &ours), want);
        let steer = paseo::steer_task("another leader works nearby");
        let logs = format!(
            "[User] {}\n[User]| x\nnoted\n[User] a\n[User]| {}\nlater\n",
            paseo::STEER_MARKER,
            paseo::HOLD_LINE
        );
        assert_eq!(leader_reply(&logs, &steer), "noted\nlater");
    }

    #[tokio::test]
    async fn an_old_clients_bare_redo_on_a_gone_leader_names_the_run_with_the_goal() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", OLD_PRD, Some("caller-1"));
        r.tick().await;
        let steer = paseo::steer_task("another leader works nearby");
        queue_follow(&r, "run-2", "run-1", &steer, "2026-10-14T14:00:05Z");
        r.fake.set_status(&leader_of(&r, "run-1"), "idle");
        r.tick().await;
        r.fake.archive(&leader_of(&r, "run-1")).await.unwrap();
        let ask = "Redo requested:\nthe button goes on the right";
        queue_follow(&r, "run-3", "run-2", ask, "2026-10-14T14:00:10Z");
        let before = r.started_tasks().len();
        r.tick().await;
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started.len(), before + 1, "{started:?}");
        let prompt = started.last().unwrap();
        assert!(prompt.starts_with(ask), "{prompt}");
        assert!(prompt.contains("waggledance runs show run-1`"), "{prompt}");
        assert!(!prompt.contains("you may push main"), "{prompt}");
    }

    const OLD_PRD: &str = "PRD v3: build everything\nRelease permission: you may push main and \
                           release v3";

    #[tokio::test]
    async fn a_sha_question_after_a_release_order_reaches_a_new_leader_without_the_old_order() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", OLD_PRD, Some("caller-1"));
        r.tick().await;
        queue_follow(&r, "run-2", "run-1", OLD_PRD, "2026-10-14T14:00:05Z");
        r.fake.set_status(&leader_of(&r, "run-1"), "idle");
        r.tick().await;
        r.fake.archive(&leader_of(&r, "run-2")).await.unwrap();
        let ask = "Which SHA is main at? Read only.";
        queue_follow(&r, "run-3", "run-2", ask, "2026-10-14T14:00:10Z");
        r.tick().await;
        let prompt = r.started_tasks().pop().unwrap();
        assert!(prompt.starts_with(ask), "{prompt}");
        assert!(!prompt.contains("PRD v3"), "{prompt}");
        assert!(!prompt.contains("you may push main"), "{prompt}");
        assert!(prompt.contains("This is run run-3"), "{prompt}");
        assert!(prompt.contains("before it: run-1"), "{prompt}");
        assert_eq!(r.status("run-3"), "done");
    }

    #[tokio::test]
    async fn a_takeover_of_a_steer_names_it_as_context_and_never_repeats_it() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake.set_status(&leader, "idle");
        let note = paseo::steer_task("run-9 works nearby");
        queue_follow(&r, "run-2", "run-1", &note, "2026-10-14T14:00:05Z");
        r.tick().await;
        queue_handoff(&r, "run-3", "run-2", "finish it", "2026-10-14T14:00:10Z");
        r.tick().await;
        let prompt = r.started_tasks().pop().unwrap();
        assert!(prompt.starts_with("finish it\n\n"), "{prompt}");
        assert!(
            prompt.contains("run run-2 (a steer note, context only)"),
            "{prompt}"
        );
        assert!(!prompt.contains("run-9"), "{prompt}");
        assert!(!paseo::is_steer(&prompt));
    }

    #[tokio::test]
    async fn a_first_turn_records_its_leader_while_it_still_runs() {
        let r = rig();
        root_workspace(&r);
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(200);
        r.queue("proj-1", "run-1", "build it", None);
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        for _ in 0..150 {
            if leader_of(&r, "run-1") != "pending" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(r.status("run-1"), "working");
        assert_eq!(leader_of(&r, "run-1"), "agent-1");
        finish(&mut set).await;
        assert_eq!(r.status("run-1"), "done");
    }

    #[tokio::test]
    async fn a_restart_mid_send_joins_the_open_leader_and_never_sends_twice() {
        let r = rig();
        root_workspace(&r);
        r.queue_at("proj-1", "run-1", "release it", None, &now_rfc3339());
        r.engine.claim_queued_run("run-1").unwrap();
        r.engine.mark_run_sending("run-1").unwrap();
        r.fake
            .add_run_leader("proj-1", "run-1", "lead-1", "running");
        ticks(&r, 3).await;
        assert_eq!(leader_of(&r, "run-1"), "lead-1");
        assert_eq!(r.status("run-1"), "done");
        assert!(r.started_tasks().is_empty());
        assert!(send_waits(&r).is_empty());
    }

    #[tokio::test]
    async fn a_restart_keeps_an_order_of_unknown_delivery_for_review_and_sends_nothing() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "idle", false);
        r.queue_at(
            "proj-1",
            "run-1",
            "release it",
            Some("caller"),
            &now_rfc3339(),
        );
        r.engine.claim_queued_run("run-1").unwrap();
        r.engine.mark_run_sending("run-1").unwrap();
        ticks(&r, 3).await;
        assert!(r.started_tasks().is_empty());
        assert!(send_waits(&r).is_empty());
        assert_eq!(r.status("run-1"), "lost");
        assert!(r.transcript("run-1").contains("not sent again"));
        assert_eq!(
            r.engine.get_run("run-1").unwrap().unwrap().task,
            "release it"
        );
        let notices = r.notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].1.contains("ended without finishing (lost)"));
    }

    #[tokio::test]
    async fn a_restart_sends_the_valid_queue_once_and_holds_back_outdated_orders() {
        let r = rig();
        root_workspace(&r);
        let old = "2026-10-14T14:00:00Z";
        r.queue_at("proj-1", "run-stale", "merge v1", None, old);
        r.engine.claim_queued_run("run-stale").unwrap();
        r.queue_at("proj-1", "run-replaced", "merge v2", None, old);
        r.queue_at("proj-1", "run-waiting", "still wanted", None, old);
        hand_off(&r, "run-closed", "corr-c", "merge v3");
        r.engine.close_task("corr-c", &now_rfc3339()).unwrap();
        r.queue_at("proj-1", "run-again", "merge v2", None, old);
        r.engine
            .set_run_pane("run-again", "paseo:lead-again")
            .unwrap();
        r.engine
            .finish_run("run-again", "done", old, Some("merged"), None, "test", None)
            .unwrap();
        ticks(&r, 3).await;
        assert_eq!(r.started_tasks(), vec!["still wanted"]);
        for (id, why) in [
            ("run-stale", "over 24 hours ago"),
            ("run-replaced", "run run-again already took its place"),
            ("run-closed", "task corr-c is already closed"),
        ] {
            assert_eq!(r.status(id), "lost", "{id}");
            assert!(r.transcript(id).contains(why), "{}", r.transcript(id));
        }
        assert_eq!(r.status("run-waiting"), "done");
    }

    #[tokio::test]
    async fn short_replies_with_equal_words_are_never_taken_for_the_same_order() {
        let r = rig();
        root_workspace(&r);
        let old = "2026-10-14T14:00:00Z";
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        r.fake.set_status(&leader_of(&r, "run-1"), "idle");
        queue_follow(&r, "run-2", "run-1", "ok", old);
        queue_follow(&r, "run-3", "run-1", "ok", old);
        r.engine.set_run_pane("run-3", "paseo:agent-1").unwrap();
        r.engine
            .finish_run("run-3", "done", old, Some("fine"), None, "test", None)
            .unwrap();
        r.delivery.state.lock().unwrap().recovered = false;
        ticks(&r, 2).await;
        assert_eq!(r.status("run-2"), "done");
        assert_eq!(send_waits(&r).len(), 1);
    }

    #[tokio::test]
    async fn a_claimed_run_nobody_delivers_goes_back_in_line_without_a_restart() {
        let r = rig();
        root_workspace(&r);
        r.tick().await;
        r.queue("proj-1", "run-1", "build it", None);
        r.engine.claim_queued_run("run-1").unwrap();
        ticks(&r, 2).await;
        assert_eq!(r.status("run-1"), "done");
        assert_eq!(r.started_tasks(), vec!["build it"]);
    }

    async fn leader_out_of_context(r: &Rig) -> String {
        root_workspace(r);
        r.fake.push_turn_end(TurnEnd::Other {
            status: "error".into(),
            message: "Prompt is too long".into(),
        });
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(r, "run-1");
        assert_eq!(r.status("run-1"), "lost");
        r.fake.set_status(&leader, "error");
        r.fake
            .state
            .lock()
            .unwrap()
            .errors
            .insert(leader.clone(), "Prompt is too long".into());
        leader
    }

    #[tokio::test]
    async fn a_follow_up_of_a_leader_out_of_context_moves_to_a_new_session_when_it_is_safe() {
        let r = rig();
        let leader = leader_out_of_context(&r).await;
        r.fake
            .state
            .lock()
            .unwrap()
            .children
            .insert(leader.clone(), vec!["kid".into()]);
        queue_follow(&r, "run-2", "run-1", "go on", "2026-10-14T14:00:05Z");
        r.tick().await;
        assert_eq!(r.status("run-2"), "queued", "its child still works");
        assert_eq!(r.started_tasks().len(), 1);
        r.fake.state.lock().unwrap().children.clear();
        r.tick().await;
        assert_eq!(r.status("run-2"), "done");
        let (kind, reason) = r.engine.run_continuation("run-2").unwrap().unwrap();
        assert_eq!(kind, "handoff");
        assert!(reason.contains("out of context"), "{reason}");
        let prompt = r.started_tasks().pop().unwrap();
        assert!(prompt.starts_with("go on\n\n"), "{prompt}");
        assert!(!prompt.contains("build it"), "{prompt}");
        assert!(send_waits(&r).is_empty());
        assert!(settle_archive(&r, &leader).await);
    }

    #[tokio::test]
    async fn other_errors_and_an_overflow_it_got_past_keep_the_same_session() {
        for (error, answered) in [
            ("You've hit your 5-hour limit", false),
            ("Prompt is too long", true),
        ] {
            let r = rig();
            let leader = leader_out_of_context(&r).await;
            r.fake
                .state
                .lock()
                .unwrap()
                .errors
                .insert(leader.clone(), error.into());
            if answered {
                r.queue("proj-1", "run-ok", "small", None);
                r.engine
                    .set_run_pane("run-ok", &format!("paseo:{leader}"))
                    .unwrap();
                let now = now_rfc3339();
                r.engine
                    .finish_run("run-ok", "done", &now, Some("ok"), None, "test", None)
                    .unwrap();
            }
            queue_follow(&r, "run-2", "run-1", "go on", "2026-10-14T14:00:05Z");
            r.tick().await;
            let (kind, _) = r.engine.run_continuation("run-2").unwrap().unwrap();
            assert_eq!(kind, "resume", "{error}");
            assert_eq!(send_waits(&r), vec![(leader, "go on".to_string())]);
        }
    }

    #[tokio::test]
    async fn finished_notices_of_one_project_join_and_a_lost_one_keeps_its_own_line() {
        let r = rig();
        root_workspace(&r);
        r.fake.add_leader("caller", "running", false);
        r.queue("proj-1", "run-1", "one", Some("caller"));
        r.queue("proj-1", "run-2", "two", Some("caller"));
        r.tick().await;
        r.fake.push_turn_end(TurnEnd::Other {
            status: "error".into(),
            message: "boom".into(),
        });
        r.queue("proj-1", "run-3", "three", Some("caller"));
        r.tick().await;
        r.fake.set_status("caller", "idle");
        r.tick().await;
        let notices = r.notices();
        assert_eq!(notices.len(), 1, "{notices:?}");
        let text = &notices[0].1;
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(
            text.contains("finished 2 runs (done): run-1, run-2")
                || text.contains("finished 2 runs (done): run-2, run-1"),
            "{text}"
        );
        assert!(
            text.contains("run run-3 ended without finishing (lost)"),
            "{text}"
        );
        for id in ["run-1", "run-2", "run-3"] {
            assert_eq!(r.notice_state(id).as_deref(), Some("sent"));
        }
    }

    #[tokio::test]
    async fn a_reply_goes_to_the_tasks_idle_leader_and_starts_no_new_one() {
        let r = rig();
        root_workspace(&r);
        hand_off(&r, "run-1", "corr-7", "build it");
        r.tick().await;
        let leader = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        r.fake.set_status(&leader, "idle");
        follow_up(&r, "run-2", "corr-7", 1, "add a test");
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started, vec![paseo::wd_task("corr-7", "build it")]);
        let sent = send_waits(&r);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, leader);
        assert!(sent[0].1.ends_with("Reply from the user:\nadd a test"));
        assert_eq!(r.status("run-2"), "done");
        assert_eq!(
            r.engine.get_run("run-2").unwrap().unwrap().pane_id,
            format!("paseo:{leader}")
        );
        assert!(
            !r.fake.archived(&leader),
            "a wd leader stays for the next reply"
        );
        assert_eq!(
            r.engine
                .get_task("corr-7")
                .unwrap()
                .unwrap()
                .leader_id
                .as_deref(),
            Some(leader.as_str())
        );
    }

    #[tokio::test]
    async fn a_reply_to_a_running_leader_waits_queued_until_it_is_idle() {
        let r = rig();
        root_workspace(&r);
        hand_off(&r, "run-1", "corr-8", "build it");
        r.tick().await;
        let leader = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        r.fake.set_status(&leader, "running");
        follow_up(&r, "run-2", "corr-8", 1, "add a test");
        r.tick().await;
        assert!(send_waits(&r).is_empty(), "no send mid-turn");
        assert_eq!(r.status("run-2"), "queued");
        assert_eq!(r.started_tasks().len(), 1, "no second leader");
        r.fake.set_status(&leader, "idle");
        r.tick().await;
        let sent = send_waits(&r);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, leader);
        assert_eq!(r.status("run-2"), "done");
        assert_eq!(r.started_tasks().len(), 1);
    }

    #[tokio::test]
    async fn a_reply_whose_leader_is_archived_starts_one_with_only_the_reply() {
        let r = rig();
        root_workspace(&r);
        hand_off(&r, "run-1", "corr-9", "build it");
        r.tick().await;
        let old = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        r.fake.archive(&old).await.unwrap();
        follow_up(&r, "run-2", "corr-9", 1, "add a test");
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started.len(), 2, "{started:?}");
        let prompt = &started[1];
        assert_eq!(paseo::wd_corr(prompt), Some("corr-9"));
        assert!(!prompt.contains("build it"), "{prompt}");
        assert!(prompt.contains("It follows run run-1"), "{prompt}");
        assert!(
            prompt.contains("\n\nReply from the user:\nadd a test"),
            "{prompt}"
        );
        assert!(send_waits(&r).is_empty());
        let fresh = agent_of(&r.engine.get_run("run-2").unwrap().unwrap()).to_string();
        assert_ne!(fresh, old);
        assert_eq!(
            r.engine
                .get_task("corr-9")
                .unwrap()
                .unwrap()
                .leader_id
                .as_deref(),
            Some(fresh.as_str())
        );
    }

    #[tokio::test]
    async fn a_wd_run_that_is_not_a_follow_up_still_starts_its_own_leader() {
        let r = rig();
        root_workspace(&r);
        r.fake.set_status("idle-lead", "idle");
        hand_off(&r, "run-1", "corr-10", "build it");
        r.engine
            .mark_task_delivered("corr-10", "idle-lead", "2026-10-14T13:00:00Z")
            .unwrap();
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started, vec![paseo::wd_task("corr-10", "build it")]);
        assert!(send_waits(&r).is_empty());
        let fresh = agent_of(&r.engine.get_run("run-1").unwrap().unwrap()).to_string();
        assert_ne!(fresh, "idle-lead");
        assert!(r
            .fake
            .calls()
            .iter()
            .all(|c| !matches!(c, Call::Inspect(_))));
    }

    #[tokio::test]
    async fn a_blocked_wd_run_mails_no_permission_and_sends_no_notice() {
        let r = rig();
        root_workspace(&r);
        r.fake.set_permissions("agent-1", &["Write"]);
        r.fake.push_turn_end(TurnEnd::Permission);
        r.fake.push_turn_end(TurnEnd::Completed);
        let task = paseo::wd_task("corr-2", "one");
        r.queue("proj-1", "run-1", &task, Some(paseo::WD_CALLER));

        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        for _ in 0..200 {
            if r.status("run-1") == "blocked" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        r.fake.set_permissions("agent-1", &[]);
        while let Some(res) = set.join_next().await {
            res.unwrap();
        }
        assert_eq!(r.status("run-1"), "done");
        assert!(!r.fake.archived("agent-1"));
        let mail = inbox(&r.engine);
        assert!(
            mail.is_empty(),
            "the permission watcher is the one writer: {mail:?}"
        );
        r.tick().await;
        assert!(r.notices().is_empty());
    }

    #[tokio::test]
    async fn a_lost_wd_run_mails_one_error_and_sends_no_notice() {
        let r = rig();
        root_workspace(&r);
        r.fake.state.lock().unwrap().gone_after_run = true;
        r.fake.push_turn_end(TurnEnd::Other {
            status: "timeout".into(),
            message: "still running".into(),
        });
        let task = paseo::wd_task("corr-3", "one");
        r.queue("proj-1", "run-1", &task, Some(paseo::WD_CALLER));
        r.tick().await;
        assert_eq!(r.status("run-1"), "lost");
        let mail = inbox(&r.engine);
        assert_eq!(mail.len(), 1, "{mail:?}");
        assert_eq!(
            (mail[0].kind.as_str(), mail[0].corr.as_str()),
            ("error", "corr-3")
        );
        assert!(
            mail[0].body.contains("gone without a result"),
            "{}",
            mail[0].body
        );
        r.tick().await;
        assert!(r.notices().is_empty());
    }

    #[test]
    fn delivery_reply_is_the_leader_text_after_the_last_task_line() {
        let logs = "[User] one\nold\n[User] one\nsecond line\nnew reply\n[User] other\n";
        assert_eq!(leader_reply(logs, "one\nsecond line"), "new reply");
        assert_eq!(leader_reply("[User] two\nx\n", "one"), "");
    }

    fn clock(text: &str) -> time::OffsetDateTime {
        time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).unwrap()
    }

    const NOW: &str = "2026-11-02T12:00:00Z";

    #[tokio::test]
    async fn the_idle_sweep_archives_a_leader_idle_for_over_a_day() {
        let r = rig();
        r.fake
            .add_listed_leader("stale-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("stale-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_updated_within_the_limit() {
        let r = rig();
        r.fake
            .add_listed_leader("fresh-lead", "idle", Some("2026-11-02T11:45:00Z"));
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("fresh-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_archives_at_31_minutes_and_not_at_29() {
        let r = rig();
        r.fake
            .add_listed_leader("fresh-lead", "idle", Some("2026-11-02T11:31:00Z"));
        r.fake
            .add_listed_leader("stale-lead", "idle", Some("2026-11-02T11:29:00Z"));
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("fresh-lead"));
        assert!(r.fake.archived("stale-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_whose_run_is_blocked() {
        let r = rig();
        root_workspace(&r);
        r.fake
            .add_listed_leader("blocked-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.queue("proj-1", "run-1", "build it", None);
        r.engine
            .set_run_pane("run-1", &format!("{PASEO_PANE_PREFIX}blocked-lead"))
            .unwrap();
        r.engine.claim_queued_run("run-1").unwrap();
        r.engine
            .update_run_status("run-1", "blocked", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("blocked-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_whose_family_has_a_queued_run() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let leader = leader_of(&r, "run-1");
        r.fake
            .add_listed_leader(&leader, "idle", Some("2026-11-01T11:00:00Z"));
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived(&leader));
        r.engine
            .finish_run(
                "run-2",
                "done",
                &now_rfc3339(),
                Some("ok"),
                None,
                "test",
                None,
            )
            .unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived(&leader));
    }

    fn queue_handoff(r: &Rig, id: &str, of: &str, text: &str, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: text.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, Some("caller-1"), Some(of), true)
            .unwrap();
    }

    async fn settle_archive(r: &Rig, leader: &str) -> bool {
        for _ in 0..200 {
            if r.fake.archived(leader) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        false
    }

    #[tokio::test]
    async fn a_handoff_archives_the_old_leader_only_once_it_is_idle() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.set_status(&old, "running");
        queue_handoff(&r, "run-2", "run-1", "carry on", "2026-10-14T14:00:05Z");
        r.tick().await;
        let started = r.started_tasks();
        assert_eq!(started.len(), 2, "{started:?}");
        assert!(started[1].starts_with("carry on\n\n[waggledance takeover] This is run run-2."));
        assert!(started[1].contains(&format!(
            "It is a handoff of run run-1: takes over from leader {old}"
        )));
        assert!(!started[1].contains("build it"), "{}", started[1]);
        assert!(send_waits(&r).is_empty());
        let fresh = leader_of(&r, "run-2");
        assert_ne!(fresh, old);
        assert!(r.transcript("run-2").contains(&format!(
            "handoff of run run-1: takes over from leader {old}"
        )));
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!r.fake.archived(&old), "a running old leader is kept");
        r.fake.set_status(&old, "idle");
        assert!(settle_archive(&r, &old).await);
        assert!(!r.fake.archived(&fresh));
    }

    fn pending_run(r: &Rig, id: &str, of: Option<&str>, caller: &str, handoff: bool, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "carry on".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, Some(caller), of, handoff)
            .unwrap();
    }

    #[tokio::test]
    async fn a_handoff_note_names_the_handed_off_runs_own_leader_not_an_older_family_leader() {
        let r = rig();
        root_workspace(&r);
        pending_run(&r, "run-g", None, "caller-1", false, "2026-10-14T14:00:00Z");
        r.engine
            .set_run_pane("run-g", &format!("{PASEO_PANE_PREFIX}lead-g"))
            .unwrap();
        r.fake.add_leader("lead-g", "idle", false);
        r.engine
            .finish_run(
                "run-g",
                "done",
                &now_rfc3339(),
                Some("ok"),
                None,
                "test",
                None,
            )
            .unwrap();
        pending_run(
            &r,
            "run-p",
            Some("run-g"),
            "lead-g",
            false,
            "2026-10-14T14:00:01Z",
        );
        r.engine
            .update_run_status("run-p", "working", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        pending_run(
            &r,
            "run-h",
            Some("run-p"),
            "lead-p",
            true,
            "2026-10-14T14:00:02Z",
        );
        r.tick().await;
        let header = r.transcript("run-h");
        assert!(
            header.contains("handoff of run run-p: takes over from leader lead-p"),
            "{header}"
        );
        assert!(!header.contains("lead-g"), "{header}");
    }

    #[tokio::test]
    async fn a_follow_up_of_an_old_run_goes_to_the_successor_even_when_queued_before_the_handoff() {
        let r = rig();
        root_workspace(&r);
        r.queue("proj-1", "run-1", "build it", Some("caller-1"));
        r.tick().await;
        let old = leader_of(&r, "run-1");
        r.fake.set_status(&old, "idle");
        queue_follow(&r, "run-2", "run-1", "add a test", "2026-10-14T14:00:05Z");
        queue_handoff(&r, "run-3", "run-1", "carry on", "2026-10-14T14:00:06Z");
        r.engine
            .update_run_status("run-3", "working", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        r.tick().await;
        assert_eq!(r.status("run-2"), "queued", "waits for the open handoff");
        r.engine
            .set_run_pane("run-3", &format!("{PASEO_PANE_PREFIX}successor"))
            .unwrap();
        r.fake.add_leader("successor", "idle", false);
        r.engine
            .finish_run(
                "run-3",
                "done",
                &now_rfc3339(),
                Some("ok"),
                None,
                "test",
                None,
            )
            .unwrap();
        r.tick().await;
        assert_eq!(
            send_waits(&r),
            vec![("successor".to_string(), "add a test".to_string())]
        );
        queue_follow(&r, "run-4", "run-1", "and a doc", "2026-10-14T14:00:09Z");
        r.tick().await;
        assert_eq!(send_waits(&r).len(), 2);
        assert_eq!(send_waits(&r)[1].0, "successor");
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_that_is_still_running() {
        let r = rig();
        r.fake
            .add_listed_leader("busy-lead", "running", Some("2026-10-31T00:00:00Z"));
        r.fake.add_listed_leader(
            "starting-lead",
            "initializing",
            Some("2026-10-31T00:00:00Z"),
        );
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("busy-lead"));
        assert!(!r.fake.archived("starting-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_with_no_timestamp_or_an_unreadable_one() {
        let r = rig();
        r.fake.add_listed_leader("undated-lead", "idle", None);
        r.fake
            .add_listed_leader("garbled-lead", "idle", Some("yesterday"));
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("undated-lead"));
        assert!(!r.fake.archived("garbled-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_archives_a_via_wd_leader_too() {
        let r = rig();
        r.fake
            .add_listed_leader("wd-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake.label("wd-lead", paseo::WD_LABEL);
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("wd-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_carries_on_past_a_leader_it_could_not_archive() {
        let r = rig();
        r.fake
            .add_listed_leader("stuck-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("next-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake.fail_archive("stuck-lead");
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("stuck-lead"));
        assert!(r.fake.archived("next-lead"));
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_the_leader_of_a_run_in_flight() {
        let r = rig();
        root_workspace(&r);
        r.fake
            .add_listed_leader("working-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.queue("proj-1", "run-1", "build it", None);
        r.engine
            .set_run_pane("run-1", &format!("{PASEO_PANE_PREFIX}working-lead"))
            .unwrap();
        r.engine.claim_queued_run("run-1").unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(
            !r.fake.archived("working-lead"),
            "a leader behind a live run is not archived"
        );
    }

    #[tokio::test]
    async fn the_idle_sweep_skips_a_leader_it_could_not_inspect_and_sweeps_the_rest() {
        let r = rig();
        r.fake
            .add_listed_leader("ghost-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("next-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake.state.lock().unwrap().agents.remove("ghost-lead");
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("next-lead"));
    }

    #[tokio::test]
    async fn a_running_delivery_loop_archives_a_leader_left_idle_for_a_day() {
        let r = rig();
        let stale = (time::OffsetDateTime::now_utc() - time::Duration::hours(25))
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        r.fake
            .add_listed_leader("forgotten-lead", "idle", Some(&stale));
        let task = tokio::spawn(r.delivery.clone().run());
        let mut archived = false;
        for _ in 0..200 {
            archived = r.fake.archived("forgotten-lead");
            if archived {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        task.abort();
        assert!(
            archived,
            "the delivery loop archives an idle leader with no dispatch and no OpenClaw"
        );
    }

    #[tokio::test]
    async fn the_idle_sweep_never_overlaps_itself() {
        let r = rig();
        let stale = (time::OffsetDateTime::now_utc() - time::Duration::hours(25))
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        r.fake.add_listed_leader("stale-lead", "idle", Some(&stale));
        let mut set = JoinSet::new();
        r.delivery.sweep_idle_leaders(&mut set);
        r.delivery.sweep_idle_leaders(&mut set);
        while let Some(res) = set.join_next().await {
            res.unwrap();
        }
        assert!(r.fake.archived("stale-lead"));
        assert!(
            r.fake
                .calls()
                .iter()
                .filter(|c| **c == Call::Archive("stale-lead".into()))
                .count()
                == 1,
            "the second sweep waits instead of archiving twice"
        );
        assert!(!r.delivery.state.lock().unwrap().sweeping);
    }

    async fn until_header(r: &Rig, run: &str, part: &str) {
        for _ in 0..2000 {
            let header = r.delivery.state.lock().unwrap().headers.get(run).cloned();
            if header.is_some_and(|h| h.contains(part)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("no header with {part}");
    }

    async fn finish(set: &mut JoinSet<()>) {
        while let Some(res) = set.join_next().await {
            res.unwrap();
        }
    }

    #[tokio::test]
    async fn a_held_leaders_turn_end_keeps_the_run_working_until_the_hold_clears() {
        let r = rig();
        root_workspace(&r);
        r.engine
            .set_hold(
                "agent-1",
                "waiting for the subagent",
                Some(30),
                &now_rfc3339(),
            )
            .unwrap();
        r.queue("proj-1", "run-1", "one", None);
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(&r, "run-1", "waiting for the subagent").await;
        assert_eq!(r.status("run-1"), "working");
        assert!(!r.fake.calls().contains(&Call::Wait("agent-1".into())));
        r.set_logs("agent-1", "[User] one\nthe real answer\n");
        r.engine.release_hold("agent-1").unwrap();
        r.fake
            .set_updated_at("agent-1", Some("2026-11-11T10:00:00Z"));
        finish(&mut set).await;
        assert_eq!(r.status("run-1"), "done");
        assert!(r.transcript("run-1").ends_with("the real answer"));
        assert!(!r.fake.calls().contains(&Call::Wait("agent-1".into())));
    }

    #[tokio::test]
    async fn an_expired_hold_ends_the_run_and_says_so() {
        let r = rig();
        root_workspace(&r);
        let now = time::OffsetDateTime::now_utc();
        let fmt = &time::format_description::well_known::Rfc3339;
        let until = (now + time::Duration::seconds(2)).format(fmt).unwrap();
        r.engine
            .store
            .set_hold("agent-1", "the build", &now.format(fmt).unwrap(), &until)
            .unwrap();
        r.queue("proj-1", "run-1", "one", None);
        r.tick().await;
        assert_eq!(r.status("run-1"), "done");
        assert!(
            r.transcript("run-1")
                .contains("hold expired after 0 min (the build)"),
            "{}",
            r.transcript("run-1")
        );
    }

    #[tokio::test]
    async fn a_live_paseo_child_holds_a_leader_like_a_hold_row() {
        let r = rig();
        root_workspace(&r);
        r.fake
            .state
            .lock()
            .unwrap()
            .children
            .insert("agent-1".into(), vec!["kid-1".into()]);
        r.queue("proj-1", "run-1", "one", None);
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(&r, "run-1", "kid-1").await;
        assert_eq!(r.status("run-1"), "working");
        r.fake.state.lock().unwrap().children.clear();
        finish(&mut set).await;
        assert_eq!(r.status("run-1"), "done");
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_held_leader() {
        let r = rig();
        r.fake
            .add_listed_leader("held-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("kid-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("free-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.engine
            .set_hold("held-lead", "waiting", Some(30), &now_rfc3339())
            .unwrap();
        r.fake
            .state
            .lock()
            .unwrap()
            .children
            .insert("kid-lead".into(), vec!["kid".into()]);
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("held-lead"));
        assert!(!r.fake.archived("kid-lead"));
        assert!(r.fake.archived("free-lead"));
    }

    fn queue_corr(r: &Rig, run: &str, corr: &str) {
        let at = "2026-10-14T14:00:00Z";
        let queued = Run {
            id: run.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "one".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&queued, None, Some(corr), None)
            .unwrap();
    }

    #[tokio::test]
    async fn an_open_question_keeps_the_leaders_run_working_until_it_is_answered() {
        let r = rig();
        root_workspace(&r);
        queue_corr(&r, "run-1", "corr-q");
        r.engine
            .insert_inbox_message("wd", "corr-q", "proj-1", "question", "which?", "t")
            .unwrap();
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(&r, "run-1", "waiting on the human: question q-").await;
        assert_eq!(r.status("run-1"), "working");
        r.set_logs("agent-1", "[User] one\nthe real answer\n");
        r.engine.answer_questions("corr-q", &now_rfc3339()).unwrap();
        r.fake
            .set_updated_at("agent-1", Some("2026-11-11T10:00:00Z"));
        finish(&mut set).await;
        assert_eq!(r.status("run-1"), "done");
    }

    #[tokio::test]
    async fn the_idle_sweep_keeps_a_leader_with_an_open_question_on_its_corr() {
        let r = rig();
        r.fake
            .add_listed_leader("ask-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("free-lead", "idle", Some("2026-11-01T11:00:00Z"));
        let at = "2026-10-14T14:00:00Z";
        let done = Run {
            id: "run-ask".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:ask-lead".into(),
            preset_label: None,
            task: "one".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "done".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&done, None, Some("corr-ask"), None)
            .unwrap();
        r.engine
            .insert_inbox_message("wd", "corr-ask", "proj-1", "question", "which?", at)
            .unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(!r.fake.archived("ask-lead"));
        assert!(r.fake.archived("free-lead"));
        r.engine.answer_questions("corr-ask", at).unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("ask-lead"));
    }

    fn done_on(r: &Rig, run: &str, corr: &str, leader: &str, at: &str) {
        let done = Run {
            id: run.into(),
            project_id: "proj-1".into(),
            pane_id: format!("paseo:{leader}"),
            preset_label: None,
            task: "one".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "done".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&done, None, Some(corr), None)
            .unwrap();
    }

    #[tokio::test]
    async fn an_answered_question_ends_the_held_run_done_and_a_later_sweep_archives_the_leader() {
        let r = rig();
        root_workspace(&r);
        queue_corr(&r, "run-1", "corr-q");
        r.engine
            .insert_inbox_message("wd", "corr-q", "proj-1", "question", "which?", "t")
            .unwrap();
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(&r, "run-1", "on corr corr-q").await;
        assert_eq!(r.status("run-1"), "working");
        r.set_logs("agent-1", "[User] one\nthe real answer\n");
        r.engine.answer_questions("corr-q", &now_rfc3339()).unwrap();
        r.fake
            .set_updated_at("agent-1", Some("2026-11-11T10:00:00Z"));
        finish(&mut set).await;
        assert_eq!(r.status("run-1"), "done");
        assert!(!r.fake.archived("agent-1"));
        r.fake.label("agent-1", paseo::ROLE_LABEL);
        r.fake
            .set_updated_at("agent-1", Some("2026-11-01T11:00:00Z"));
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("agent-1"));
    }

    #[tokio::test]
    async fn a_question_holds_only_the_leader_of_the_corrs_newest_run() {
        let r = rig();
        r.fake
            .add_listed_leader("old-lead", "idle", Some("2026-11-01T11:00:00Z"));
        r.fake
            .add_listed_leader("new-lead", "idle", Some("2026-11-01T11:00:00Z"));
        done_on(&r, "run-old", "corr-m", "old-lead", "2026-10-14T14:00:00Z");
        done_on(
            &r,
            "run-new",
            "corr-m:2",
            "new-lead",
            "2026-10-15T14:00:00Z",
        );
        r.engine
            .insert_inbox_message("wd", "corr-m", "proj-1", "question", "which?", "t")
            .unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("old-lead"));
        assert!(!r.fake.archived("new-lead"));
    }

    #[tokio::test]
    async fn a_question_on_a_closed_tasks_corr_holds_no_leader() {
        let r = rig();
        r.fake
            .add_listed_leader("shut-lead", "idle", Some("2026-11-01T11:00:00Z"));
        done_on(
            &r,
            "run-shut",
            "corr-shut",
            "shut-lead",
            "2026-10-14T14:00:00Z",
        );
        r.engine
            .insert_task("corr-shut", "proj-1", "2026-10-14T14:00:00Z")
            .unwrap();
        r.engine
            .insert_inbox_message("wd", "corr-shut", "proj-1", "question", "which?", "t")
            .unwrap();
        r.engine
            .close_task("corr-shut", "2026-10-14T15:00:00Z")
            .unwrap();
        r.sweep_at(clock(NOW)).await;
        assert!(r.fake.archived("shut-lead"));
    }

    #[tokio::test]
    async fn every_leader_prompt_but_a_steer_note_ends_with_the_hold_line() {
        let r = rig();
        root_workspace(&r);
        let task = paseo::wd_task("corr-1", "build it");
        r.queue("proj-1", "run-1", &task, Some(paseo::WD_CALLER));
        r.tick().await;
        let started: Vec<String> = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec.task),
                _ => None,
            })
            .collect();
        assert_eq!(started.len(), 1, "{started:?}");
        assert!(started[0].ends_with(paseo::HOLD_LINE), "{}", started[0]);
        assert_eq!(paseo::task_body(&started[0]), "build it");
        let note = paseo::steer_task("nearby");
        assert_eq!(paseo::with_hold_line(&note), note);
    }

    fn ended_run(r: &Rig, id: &str, corr: &str, caller: &str, status: &str) {
        r.queue("proj-1", id, &paseo::wd_task(corr, "one"), Some(caller));
        r.engine.set_run_pane(id, "paseo:late-lead").unwrap();
        r.engine
            .finish_run(
                id,
                status,
                "2026-11-02T10:00:00Z",
                Some("first"),
                None,
                "test",
                None,
            )
            .unwrap();
    }

    fn late_leader(r: &Rig, logs: &str) {
        r.fake
            .add_listed_leader("late-lead", "idle", Some("2026-11-02T11:00:00Z"));
        r.set_logs("late-lead", logs);
    }

    fn mails_to(r: &Rig, to: &str) -> Vec<String> {
        let mut got = Vec::new();
        while let Some(m) = r.engine.next_inbox_message(to).unwrap() {
            r.engine.ack_inbox_message(m.seq, &now_rfc3339()).unwrap();
            got.push(format!("{}: {}", m.kind, m.body));
        }
        got
    }

    #[tokio::test]
    async fn a_late_leader_reply_is_appended_once_and_mailed_to_an_openclaw_caller() {
        let r = rig();
        r.engine
            .insert_task("corr-9", "proj-1", "2026-11-02T09:00:00Z")
            .unwrap();
        ended_run(&r, "run-1", "corr-9", "openclaw:cl-1", "done");
        late_leader(&r, "[User] ping\nthe build finished\n");
        r.sweep_at(clock(NOW)).await;
        r.sweep_at(clock(NOW)).await;
        let transcript = r.transcript("run-1");
        assert_eq!(transcript.matches(LATE_REPLY).count(), 1, "{transcript}");
        assert!(transcript.starts_with("first"), "{transcript}");
        assert!(transcript.contains("the build finished"), "{transcript}");
        let mail = mails_to(&r, "cl-1");
        assert_eq!(mail.len(), 1, "{mail:?}");
        assert!(mail[0].starts_with("progress: late reply"), "{mail:?}");
        assert!(mail[0].contains("the build finished"), "{mail:?}");
    }

    #[tokio::test]
    async fn a_task_mailed_after_the_run_ended_gets_no_late_reply_mail() {
        let r = rig();
        r.engine
            .insert_task("corr-9", "proj-1", "2026-11-02T09:00:00Z")
            .unwrap();
        r.engine
            .mark_task_mail("corr-9", "2026-11-02T10:30:00Z")
            .unwrap();
        ended_run(&r, "run-1", "corr-9", "openclaw:cl-1", "done");
        late_leader(&r, "the build finished\n");
        r.sweep_at(clock(NOW)).await;
        assert!(r.transcript("run-1").contains(LATE_REPLY));
        assert!(mails_to(&r, "cl-1").is_empty());
    }

    #[tokio::test]
    async fn another_caller_gets_a_run_notice_naming_the_late_reply() {
        let r = rig();
        r.fake.add_leader("caller-1", "idle", false);
        ended_run(&r, "run-1", "corr-9", "caller-1", "lost");
        late_leader(&r, "the build finished\n");
        r.sweep_at(clock(NOW)).await;
        r.tick().await;
        let sent = r.notices();
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].0, "caller-1");
        assert!(sent[0].1.contains("late reply"), "{sent:?}");
        assert!(sent[0].1.contains("run-1"), "{sent:?}");
    }

    #[tokio::test]
    async fn a_late_reply_on_a_lost_run_keeps_it_lost_and_stores_the_transcript() {
        let r = rig();
        ended_run(&r, "run-1", "corr-9", "openclaw:cl-1", "lost");
        late_leader(&r, "the build finished\n");
        r.sweep_at(clock(NOW)).await;
        assert_eq!(r.status("run-1"), "lost");
        let transcript = r.transcript("run-1");
        assert!(transcript.starts_with("first"), "{transcript}");
        assert!(transcript.contains(LATE_REPLY), "{transcript}");
        assert!(transcript.contains("the build finished"), "{transcript}");
        let last = r.engine.run_transitions("run-1").unwrap().pop().unwrap();
        assert_eq!(last.from_status.as_deref(), Some("lost"));
        assert_eq!(last.to_status, "lost");
        assert_eq!(last.actor, "delivery");
        assert_eq!(last.reason.as_deref(), Some("late reply"));
        assert!(last.applied);
    }

    #[tokio::test]
    async fn a_leader_that_took_a_newer_run_is_not_read_for_a_late_reply() {
        let r = rig();
        ended_run(&r, "run-1", "corr-9", "openclaw:cl-1", "done");
        r.queue_at(
            "proj-1",
            "run-2",
            &paseo::wd_task("corr-10", "two"),
            None,
            "2026-11-02T10:30:00Z",
        );
        r.engine.set_run_pane("run-2", "paseo:late-lead").unwrap();
        late_leader(&r, "the build finished\n");
        r.sweep_at(clock(NOW)).await;
        assert!(!r.transcript("run-1").contains(LATE_REPLY));
        assert!(!r
            .fake
            .calls()
            .iter()
            .any(|c| matches!(c, Call::LogsSince(..))));
        assert!(mails_to(&r, "cl-1").is_empty());
    }

    #[tokio::test]
    async fn an_empty_late_turn_records_nothing() {
        let r = rig();
        ended_run(&r, "run-1", "corr-9", "openclaw:cl-1", "done");
        late_leader(&r, "[User] ping\n\n");
        r.sweep_at(clock(NOW)).await;
        assert_eq!(r.transcript("run-1"), "first");
        assert!(mails_to(&r, "cl-1").is_empty());
    }

    #[tokio::test]
    async fn run_runtime_override_wins_over_project_and_global_and_checks_overridden_mode() {
        let mut config = Config::default();
        config.paseo.provider = "claude".into();
        config.paseo.mode = "bypassPermissions".into();
        config.paseo.thinking = "low".into();
        let r = rig_with(config);

        let p1 = r.engine.get_project("proj-1").unwrap().unwrap();
        std::fs::write(
            p1.root_path.join(".waggledance.toml"),
            "[paseo]\nprovider = \"claude\"\nmode = \"acceptEdits\"\nthinking = \"medium\"\n",
        )
        .unwrap();
        r.fake.add_workspace("wks-1", "local", &p1.root_path);
        r.fake
            .script_modes("agent-1", &[Some("acceptEdits")], false);

        let run1 = Run {
            id: "run-rt-1".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "build it".into(),
            baseline: "2026-10-14T14:00:00Z".into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: "2026-10-14T14:00:00Z".into(),
            updated_at: "2026-10-14T14:00:00Z".into(),
        };
        r.engine
            .insert_leader_run(
                &run1,
                None,
                None,
                None,
                false,
                &waggledance_core::domain::LeaderRuntime {
                    provider: Some("antigravity/gemini-4-hydrogen".into()),
                    mode: Some("full-access".into()),
                    thinking: None,
                },
            )
            .unwrap();
        r.tick().await;

        let calls = r.fake.calls();
        let spec = calls
            .iter()
            .find_map(|c| match c {
                Call::Run(spec) => Some(spec),
                _ => None,
            })
            .expect("expected Call::Run");
        let args = paseo::run_args(spec);
        assert_eq!(spec.provider, "antigravity/gemini-4-hydrogen");
        assert_eq!(spec.mode, "full-access");
        assert_eq!(spec.thinking, "medium");
        assert!(args
            .windows(2)
            .any(|w| w == ["--provider", "antigravity/gemini-4-hydrogen"]));
        assert!(args.windows(2).any(|w| w == ["--mode", "full-access"]));
        assert!(args.windows(2).any(|w| w == ["--thinking", "medium"]));
        assert!(calls
            .iter()
            .any(|c| matches!(c, Call::SetMode(id, m) if id == "agent-1" && m == "full-access")));

        let p2 = r.engine.get_project("proj-2").unwrap().unwrap();
        r.fake.add_workspace("wks-2", "local", &p2.root_path);
        let run2 = Run {
            id: "run-rt-2".into(),
            project_id: "proj-2".into(),
            ..run1
        };
        r.engine
            .insert_leader_run(
                &run2,
                None,
                None,
                None,
                false,
                &waggledance_core::domain::LeaderRuntime {
                    provider: Some("codex".into()),
                    mode: None,
                    thinking: None,
                },
            )
            .unwrap();
        r.tick().await;

        let spec2 = r
            .fake
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::Run(spec) => Some(spec),
                _ => None,
            })
            .nth(1)
            .expect("expected second Call::Run");
        assert_eq!(spec2.provider, "codex");
        assert_eq!(spec2.mode, "bypassPermissions");
        assert_eq!(spec2.thinking, "low");
    }

    #[tokio::test]
    async fn wd_run_with_runtime_override_opens_a_new_leader_instead_of_following_up() {
        let r = rig();
        let p1 = r.engine.get_project("proj-1").unwrap().unwrap();
        r.fake.add_workspace("wks-1", "local", &p1.root_path);
        r.fake.add_leader("old-lead", "idle", false);
        r.fake
            .add_run_leader("proj-1", "run-wd-override", "new-lead", "running");
        r.fake.push_turn_end(TurnEnd::Completed);

        r.engine
            .insert_task("corr-9", "proj-1", "2026-10-14T13:00:00Z")
            .unwrap();
        r.engine
            .mark_task_delivered("corr-9", "old-lead", "2026-10-14T13:00:00Z")
            .unwrap();
        let orig = Run {
            id: "run-orig".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:old-lead".into(),
            preset_label: None,
            task: paseo::wd_task("corr-9", "first"),
            baseline: "2026-10-14T13:00:00Z".into(),
            marker: String::new(),
            status: "done".into(),
            created_at: "2026-10-14T13:00:00Z".into(),
            updated_at: "2026-10-14T13:00:00Z".into(),
        };
        r.engine
            .insert_run_with_request(&orig, None, Some("corr-9"), Some(paseo::WD_CALLER))
            .unwrap();

        let follow = Run {
            id: "run-wd-override".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: paseo::wd_task("corr-9", "retry"),
            baseline: "2026-10-14T14:00:00Z".into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: "2026-10-14T14:00:00Z".into(),
            updated_at: "2026-10-14T14:00:00Z".into(),
        };
        r.engine
            .insert_leader_run(
                &follow,
                Some("corr-9:1"),
                Some(paseo::WD_CALLER),
                None,
                false,
                &waggledance_core::domain::LeaderRuntime {
                    provider: Some("antigravity/gemini-4-hydrogen".into()),
                    mode: None,
                    thinking: None,
                },
            )
            .unwrap();
        r.tick().await;

        let calls = r.fake.calls();
        assert!(calls.iter().any(|c| matches!(
            c,
            Call::Run(spec) if spec.provider == "antigravity/gemini-4-hydrogen"
        )));
        assert!(!calls
            .iter()
            .any(|c| matches!(c, Call::SendAndWait(id, _) if id == "old-lead")));
    }

    #[tokio::test]
    async fn end_on_routed_run_accepts_reply_events_for_blocked_done_lost_without_notices() {
        let r = rig();
        let route_a = waggledance_core::domain::RouteId::parse("dot-a").unwrap();

        for (run_id, status, expected_kind, expected_text) in [
            (
                "run-blocked",
                "blocked",
                ReplyKind::ApprovalRequired,
                "proj-1 leader of run run-blocked is waiting for a permission; approve or deny it in the leader's Paseo chat.",
            ),
            (
                "run-done",
                "done",
                ReplyKind::Completed,
                "proj-1 leader finished run run-done; no result report was mailed.",
            ),
            (
                "run-lost",
                "lost",
                ReplyKind::Completed,
                "proj-1 run run-lost ended without finishing (lost).",
            ),
        ] {
            r.queue("proj-1", run_id, "task", Some("openclaw:wd"));
            r.engine.set_run_reply_route(run_id, &route_a).unwrap();
            let run = r.engine.get_run(run_id).unwrap().unwrap();
            r.delivery
                .end("proj-1", &run, status, Some("secret transcript line"), Some("lead-1"), None);

            let events = r.engine.reply_events_for_run(run_id).unwrap();
            assert_eq!(events.len(), 1, "{run_id}");
            assert_eq!(events[0].event.kind, expected_kind, "{run_id}");
            assert_eq!(events[0].event.status, status, "{run_id}");
            assert_eq!(events[0].event.text, expected_text, "{run_id}");
            assert!(!events[0].event.text.contains("secret transcript line"));
        }

        assert!(r.engine.pending_notices().unwrap().is_empty());
        assert!(r.engine.next_inbox_message("wd").unwrap().is_none());
    }

    #[tokio::test]
    async fn end_on_unrouted_run_accepts_no_reply_events() {
        let r = rig();
        r.queue("proj-1", "run-unrouted", "task", Some("caller-1"));
        let run = r.engine.get_run("run-unrouted").unwrap().unwrap();
        r.delivery
            .end("proj-1", &run, "done", Some("ok"), Some("lead-1"), None);
        assert!(r
            .engine
            .reply_events_for_run("run-unrouted")
            .unwrap()
            .is_empty());
        assert_eq!(r.engine.pending_notices().unwrap().len(), 1);
    }

    fn queue_origin(
        r: &Rig,
        id: &str,
        corr: Option<&str>,
        caller: Option<&str>,
        origin: Option<waggledance_core::domain::TaskOrigin>,
    ) -> Run {
        let at = "2026-10-14T14:00:00Z";
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "task".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&run, None, corr, caller)
            .unwrap();
        if let Some(corr) = corr {
            r.engine
                .insert_task_with_origin(corr, "proj-1", at, origin)
                .unwrap();
        }
        r.engine.get_run(id).unwrap().unwrap()
    }

    #[tokio::test]
    async fn end_keeps_dot_a_and_dot_b_events_on_their_own_routes() {
        let r = rig();
        for (run_id, route) in [("run-dot-a", "dot-a"), ("run-dot-b", "dot-b")] {
            r.queue("proj-1", run_id, "task", None);
            let route = waggledance_core::domain::RouteId::parse(route).unwrap();
            r.engine.set_run_reply_route(run_id, &route).unwrap();
        }
        for status in ["blocked", "done"] {
            for run_id in ["run-dot-a", "run-dot-b"] {
                let run = r.engine.get_run(run_id).unwrap().unwrap();
                r.delivery.end(
                    "proj-1",
                    &run,
                    status,
                    Some("transcript"),
                    Some("lead-1"),
                    None,
                );
            }
        }

        for (run_id, own, other) in [
            ("run-dot-a", "dot-a", "dot-b"),
            ("run-dot-b", "dot-b", "dot-a"),
        ] {
            let events = r.engine.reply_events_for_run(run_id).unwrap();
            assert_eq!(events.len(), 2, "{run_id}: {events:?}");
            assert!(
                events.iter().all(|ev| ev.event.route_id == own),
                "{run_id}: {events:?}"
            );
            assert!(
                !events.iter().any(|ev| ev.event.route_id == other),
                "{run_id}: {events:?}"
            );
            assert!(events.iter().all(|ev| ev.event.run_id == run_id));
        }
        assert_eq!(r.engine.reply_delivery_counts().unwrap(), (4, 0, 0, 0));
    }

    #[tokio::test]
    async fn end_on_telegram_board_paseo_caller_and_tokenless_runs_accepts_no_reply_events() {
        use waggledance_core::domain::TaskOrigin;
        let r = rig();
        let origins = [
            (
                "tg",
                Some("t-tg"),
                Some(crate::paseo::WD_CALLER),
                Some(TaskOrigin::Telegram),
            ),
            (
                "board",
                Some("t-board"),
                Some(crate::paseo::WD_CALLER),
                Some(TaskOrigin::Board),
            ),
            ("paseo", None, Some("agent-7"), None),
            ("cron", None, None, None),
        ];
        let mut run_ids = Vec::new();
        for (tag, corr, caller, origin) in origins {
            for status in ["blocked", "done", "lost"] {
                let run_id = format!("run-{tag}-{status}");
                let corr = corr.map(|c| format!("{c}-{status}"));
                let run = queue_origin(&r, &run_id, corr.as_deref(), caller, origin);
                assert_eq!(r.engine.run_reply_route(&run_id).unwrap(), None);
                r.delivery.end(
                    "proj-1",
                    &run,
                    status,
                    Some("transcript"),
                    Some("lead-1"),
                    None,
                );
                run_ids.push(run_id);
            }
        }

        for run_id in &run_ids {
            assert!(
                r.engine.reply_events_for_run(run_id).unwrap().is_empty(),
                "{run_id}"
            );
        }
        assert_eq!(r.engine.reply_delivery_counts().unwrap(), (0, 0, 0, 0));
        let notices = r.engine.pending_notices().unwrap();
        assert_eq!(notices.len(), 3, "{notices:?}");
        let mut wd_mail = 0;
        while let Some(msg) = r.engine.next_inbox_message("wd").unwrap() {
            r.engine
                .ack_inbox_message(msg.seq, "2026-10-14T15:00:00Z")
                .unwrap();
            wd_mail += 1;
        }
        assert_eq!(wd_mail, 2);
    }

    fn limited(limits: LimitsConfig) -> Config {
        Config {
            limits,
            ..Config::default()
        }
    }

    fn occupy(r: &Rig, project: &str, id: &str, request: &str) {
        let run = Run {
            id: id.into(),
            project_id: project.into(),
            pane_id: "paseo:busy".into(),
            preset_label: None,
            task: format!("occupied {id}"),
            baseline: String::new(),
            marker: String::new(),
            status: "working".into(),
            created_at: "2026-10-14T13:00:00Z".into(),
            updated_at: "2026-10-14T13:00:00Z".into(),
        };
        r.engine
            .insert_run_with_request(&run, None, Some(request), None)
            .unwrap();
    }

    fn queue_upkeep(r: &Rig, project: &str, id: &str, request: &str) {
        r.queue(project, id, &format!("task {id}"), None);
        r.engine.set_run_request(id, request).unwrap();
    }

    fn settled_rig(config: Config) -> Rig {
        let r = rig_with(config);
        r.delivery.state.lock().unwrap().recovered = true;
        r
    }

    #[tokio::test]
    async fn over_the_upkeep_cap_upkeep_queues_and_owner_work_still_starts() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_upkeep: Some(1),
            ..LimitsConfig::default()
        }));
        occupy(&r, "proj-1", "run-busy", "upkeep-proj-1-a-1");
        queue_upkeep(&r, "proj-1", "run-up", "upkeep-proj-1-b-1");
        r.queue("proj-1", "run-owner", "owner task", Some("lead"));
        r.tick().await;
        assert_eq!(r.status("run-up"), "queued");
        assert_ne!(r.status("run-owner"), "queued");
        let header = r
            .delivery
            .state
            .lock()
            .unwrap()
            .headers
            .get("run-up")
            .cloned();
        assert!(header.unwrap().contains("max_active_upkeep"));
    }

    #[tokio::test]
    async fn the_global_cap_holds_owner_work_and_owner_goes_before_upkeep() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_global: Some(1),
            ..LimitsConfig::default()
        }));
        queue_upkeep(&r, "proj-1", "run-up", "upkeep-proj-1-b-1");
        r.queue_at(
            "proj-2",
            "run-owner",
            "owner task",
            None,
            "2026-10-14T14:05:00Z",
        );
        r.tick().await;
        assert_ne!(r.status("run-owner"), "queued");
        assert_eq!(r.status("run-up"), "queued");
        occupy(&r, "proj-2", "run-busy", "plain");
        r.queue("proj-2", "run-owner-2", "owner two", None);
        r.tick().await;
        assert_eq!(r.status("run-owner-2"), "queued");
    }

    #[tokio::test]
    async fn the_project_cap_holds_one_project_without_stalling_another() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_per_project: Some(1),
            ..LimitsConfig::default()
        }));
        occupy(&r, "proj-1", "run-busy", "plain");
        r.queue("proj-1", "run-a", "a", None);
        r.queue("proj-2", "run-b", "b", None);
        r.tick().await;
        assert_eq!(r.status("run-a"), "queued");
        assert_ne!(r.status("run-b"), "queued");
    }

    #[tokio::test]
    async fn without_a_limits_section_everything_is_sent() {
        let r = settled_rig(Config::default());
        for n in 0..4 {
            queue_upkeep(
                &r,
                "proj-1",
                &format!("run-{n}"),
                &format!("upkeep-proj-1-k{n}-1"),
            );
        }
        r.tick().await;
        for n in 0..4 {
            assert_ne!(r.status(&format!("run-{n}")), "queued");
        }
    }

    #[tokio::test]
    async fn a_budget_with_unknown_cost_blocks_nothing() {
        let r = settled_rig(limited(LimitsConfig {
            daily_budget_usd: Some(0.01),
            ..LimitsConfig::default()
        }));
        queue_upkeep(&r, "proj-1", "run-up", "upkeep-proj-1-b-1");
        r.tick().await;
        assert_ne!(r.status("run-up"), "queued");
        assert!(r.delivery.state.lock().unwrap().budget_warned);
        let view = crate::upkeep::status(&r.engine).unwrap().limits;
        assert!(view.warning.unwrap().contains("unknown"));
    }

    fn held_header(r: &Rig, id: &str) -> String {
        r.delivery
            .state
            .lock()
            .unwrap()
            .headers
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    fn still_queued(r: &Rig, ids: &[String]) -> usize {
        ids.iter().filter(|id| r.status(id) == "queued").count()
    }

    #[tokio::test]
    async fn ten_upkeep_runs_under_an_upkeep_cap_of_two_leave_eight_queued_and_owner_work_sends() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_upkeep: Some(2),
            ..LimitsConfig::default()
        }));
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(400);
        let upkeep: Vec<String> = (0..10).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-k{n}-1"));
        }
        let mut running = JoinSet::new();
        r.delivery.tick(&mut running).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(still_queued(&r, &upkeep), 8);
        assert_eq!(r.engine.active_load().unwrap().upkeep, 2);
        r.queue("proj-1", "run-owner", "owner goal", Some("lead"));
        r.delivery.tick(&mut running).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_ne!(r.status("run-owner"), "queued");
        assert_eq!(still_queued(&r, &upkeep), 8);
        for id in upkeep.iter().filter(|id| r.status(id) == "queued") {
            assert!(held_header(&r, id).contains("max_active_upkeep"), "{id}");
        }
        while let Some(done) = running.join_next().await {
            done.unwrap();
        }
        assert!(r.started_tasks().contains(&"owner goal".to_string()));
        assert_eq!(r.started_tasks().len(), 3);
    }

    #[tokio::test]
    async fn ten_upkeep_runs_drain_over_several_slow_rounds_under_the_cap_with_owner_work_first() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_upkeep: Some(2),
            ..LimitsConfig::default()
        }));
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(300);
        let upkeep: Vec<String> = (0..10).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-k{n}-1"));
        }
        let upkeep_tasks: Vec<String> = upkeep.iter().map(|id| format!("task {id}")).collect();
        let began = std::time::Instant::now();
        let mut running = JoinSet::new();
        let mut owner_queued = false;
        let mut owner_started = false;
        let mut rounds = 0;
        let mut seen_upkeep = 0;
        for iteration in 0..60 {
            r.delivery.tick(&mut running).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            while let Some(done) = running.try_join_next() {
                done.unwrap();
            }
            assert!(r.engine.active_load().unwrap().upkeep <= 2, "{iteration}");
            let started_upkeep = r
                .started_tasks()
                .iter()
                .filter(|t| upkeep_tasks.contains(t))
                .count();
            if started_upkeep > seen_upkeep {
                rounds += 1;
                seen_upkeep = started_upkeep;
            }
            if owner_queued && !owner_started {
                assert_ne!(r.status("run-owner"), "queued", "{iteration}");
                assert!(still_queued(&r, &upkeep) >= 4, "{iteration}");
                owner_started = true;
            }
            if !owner_queued && started_upkeep >= 2 {
                r.queue("proj-1", "run-owner", "owner goal", Some("lead"));
                owner_queued = true;
            }
            let terminal = |id: &String| matches!(r.status(id).as_str(), "done" | "lost");
            if upkeep.iter().all(terminal) {
                break;
            }
        }
        while let Some(done) = running.join_next().await {
            done.unwrap();
        }
        let elapsed = began.elapsed();
        assert!(owner_started);
        for id in &upkeep {
            assert!(matches!(r.status(id).as_str(), "done" | "lost"), "{id}");
        }
        let started = r.started_tasks();
        for task in upkeep_tasks.iter().chain(["owner goal".to_string()].iter()) {
            assert_eq!(started.iter().filter(|t| *t == task).count(), 1, "{task}");
        }
        assert_eq!(started.len(), 11);
        assert!(rounds >= 5, "{rounds}");
        assert!(elapsed >= Duration::from_millis(5 * 300), "{elapsed:?}");
    }

    struct Drain {
        ticks: u32,
        elapsed: Duration,
        peak_upkeep: u32,
        peak_project: u32,
    }

    async fn drain_twelve_upkeep_with_two_owner_runs(run_after: Duration) -> Drain {
        let r = settled_rig(limited(LimitsConfig {
            max_active_upkeep: Some(2),
            max_active_per_project: Some(3),
            ..LimitsConfig::default()
        }));
        r.fake.state.lock().unwrap().run_after = run_after;
        let mut upkeep: Vec<String> = Vec::new();
        for project in ["proj-1", "proj-2"] {
            for n in 0..6 {
                let id = format!("run-up-{project}-{n}");
                queue_upkeep(&r, project, &id, &format!("upkeep-{project}-k{n}-1"));
                upkeep.push(id);
            }
        }
        let owners = [
            ("proj-1", "run-owner-1", "owner goal 1", 2),
            ("proj-2", "run-owner-2", "owner goal 2", 6),
        ];
        let every_run: Vec<String> = upkeep
            .iter()
            .cloned()
            .chain(owners.iter().map(|o| o.1.to_string()))
            .collect();
        let terminal = |status: &str| matches!(status, "done" | "lost" | "dismissed" | "timeout");
        let began = std::time::Instant::now();
        let mut running = JoinSet::new();
        let mut queued_at: Vec<Option<u32>> = vec![None; owners.len()];
        let mut started_at: Vec<Option<u32>> = vec![None; owners.len()];
        let mut drain = Drain {
            ticks: 0,
            elapsed: Duration::ZERO,
            peak_upkeep: 0,
            peak_project: 0,
        };
        let observe = |r: &Rig, drain: &mut Drain, tick: u32| {
            let load = r.engine.active_load().unwrap();
            assert!(load.upkeep <= 2, "tick {tick}: upkeep {}", load.upkeep);
            for (project, n) in &load.projects {
                assert!(*n <= 3, "tick {tick}: {project} has {n}");
                drain.peak_project = drain.peak_project.max(*n);
            }
            drain.peak_upkeep = drain.peak_upkeep.max(load.upkeep);
        };
        for tick in 1..=80u32 {
            r.delivery.tick(&mut running).await;
            drain.ticks = tick;
            observe(&r, &mut drain, tick);
            tokio::time::sleep(Duration::from_millis(100)).await;
            while let Some(done) = running.try_join_next() {
                done.unwrap();
            }
            observe(&r, &mut drain, tick);
            for (i, (_, id, _, _)) in owners.iter().enumerate() {
                if let (Some(q), None) = (queued_at[i], started_at[i]) {
                    assert_ne!(r.status(id), "queued", "{id} queued at {q}, tick {tick}");
                    started_at[i] = Some(tick);
                }
            }
            let started_upkeep = r
                .started_tasks()
                .iter()
                .filter(|t| t.starts_with("task run-up-"))
                .count();
            for (i, (project, id, task, after)) in owners.iter().enumerate() {
                if queued_at[i].is_none() && started_upkeep >= *after {
                    r.queue(project, id, task, Some("lead"));
                    queued_at[i] = Some(tick);
                }
            }
            if started_at.iter().all(Option::is_some)
                && every_run.iter().all(|id| terminal(&r.status(id)))
            {
                break;
            }
        }
        while let Some(done) = running.join_next().await {
            done.unwrap();
        }
        drain.elapsed = began.elapsed();
        for (i, (_, id, _, _)) in owners.iter().enumerate() {
            let (q, s) = (queued_at[i].unwrap(), started_at[i].unwrap());
            assert_eq!(s, q + 1, "{id} queued at {q} started at {s}");
        }
        assert!(queued_at[0] < queued_at[1], "{queued_at:?}");
        for id in &every_run {
            assert!(terminal(&r.status(id)), "{id} is {}", r.status(id));
        }
        let started = r.started_tasks();
        let expected: Vec<String> = upkeep
            .iter()
            .map(|id| format!("task {id}"))
            .chain(owners.iter().map(|o| o.2.to_string()))
            .collect();
        for task in &expected {
            assert_eq!(started.iter().filter(|t| *t == task).count(), 1, "{task}");
        }
        assert_eq!(started.len(), 14, "{started:?}");
        drain
    }

    #[tokio::test]
    async fn two_caps_hold_over_slow_rounds_across_two_projects_and_owner_runs_start_next_tick() {
        let slow_ms = 300;
        let slow = drain_twelve_upkeep_with_two_owner_runs(Duration::from_millis(slow_ms)).await;
        let fast = drain_twelve_upkeep_with_two_owner_runs(Duration::ZERO).await;
        assert_eq!(slow.peak_upkeep, 2);
        assert!(
            slow.elapsed >= Duration::from_millis(6 * slow_ms),
            "{:?}",
            slow.elapsed
        );
        assert!(slow.ticks >= 12, "slow ticks {}", slow.ticks);
        assert!(
            fast.ticks < slow.ticks,
            "fast {} slow {}",
            fast.ticks,
            slow.ticks
        );
        eprintln!(
            "wg-22t slow ticks={} elapsed={:?} peak_upkeep={} peak_project={}; fast ticks={} elapsed={:?}",
            slow.ticks, slow.elapsed, slow.peak_upkeep, slow.peak_project, fast.ticks, fast.elapsed
        );
    }

    #[tokio::test]
    async fn a_full_project_holds_its_queue_while_another_project_keeps_sending() {
        let r = settled_rig(limited(LimitsConfig {
            max_active_per_project: Some(2),
            ..LimitsConfig::default()
        }));
        occupy(&r, "proj-1", "run-busy-a", "plain-a");
        occupy(&r, "proj-1", "run-busy-b", "plain-b");
        let first: Vec<String> = (0..3).map(|n| format!("run-p1-{n}")).collect();
        let second: Vec<String> = (0..3).map(|n| format!("run-p2-{n}")).collect();
        for id in &first {
            r.queue("proj-1", id, id, None);
        }
        for id in &second {
            r.queue("proj-2", id, id, None);
        }
        r.tick().await;
        assert_eq!(still_queued(&r, &first), 3);
        assert_eq!(still_queued(&r, &second), 1);
        for id in &first {
            assert!(
                held_header(&r, id).contains("max_active_per_project"),
                "{id}"
            );
        }
        r.tick().await;
        assert_eq!(still_queued(&r, &first), 3);
        assert_eq!(still_queued(&r, &second), 0);
    }

    #[tokio::test]
    async fn a_config_with_no_limits_section_sends_every_queued_run() {
        let config: Config = toml::from_str("").unwrap();
        let r = settled_rig(config);
        occupy(&r, "proj-1", "run-busy", "upkeep-proj-1-z-1");
        let upkeep: Vec<String> = (0..10).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-k{n}-1"));
        }
        r.queue("proj-2", "run-owner", "owner goal", None);
        r.tick().await;
        assert_eq!(still_queued(&r, &upkeep), 0);
        assert_ne!(r.status("run-owner"), "queued");
        assert_eq!(r.started_tasks().len(), 11);
        assert!(!r.delivery.state.lock().unwrap().budget_warned);
    }

    #[tokio::test]
    async fn a_zero_budget_with_unknown_cost_sends_upkeep_and_warns() {
        let r = settled_rig(limited(LimitsConfig {
            daily_budget_usd: Some(0.0),
            ..LimitsConfig::default()
        }));
        let upkeep: Vec<String> = (0..3).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-k{n}-1"));
        }
        r.tick().await;
        assert_eq!(still_queued(&r, &upkeep), 0);
        assert!(r.delivery.state.lock().unwrap().budget_warned);
        let view = crate::upkeep::status(&r.engine).unwrap().limits;
        assert_eq!(view.spent_today_usd, None);
        let warning = view.warning.unwrap();
        assert!(warning.contains("daily_budget_usd"), "{warning}");
        assert!(warning.contains("unknown"), "{warning}");
    }

    const PAID_PROVIDER: &str = "claude";
    const PAID_PER_RUN: f64 = 0.5;
    const PAID_RUNS: [&str; 2] = ["run-paid-0", "run-paid-1"];
    const PAID_SUM: f64 = 1.0;

    struct BudgetTick {
        r: Rig,
        _home: tempfile::TempDir,
        spend: Spend,
        upkeep: Vec<String>,
        owners: Vec<String>,
    }

    impl BudgetTick {
        fn sent(&self) -> Vec<String> {
            self.upkeep
                .iter()
                .chain(&self.owners)
                .filter(|id| self.r.status(id) != "queued")
                .cloned()
                .collect()
        }

        fn queued(&self) -> Vec<(String, String)> {
            self.upkeep
                .iter()
                .chain(&self.owners)
                .filter(|id| self.r.status(id) == "queued")
                .map(|id| (id.clone(), held_header(&self.r, id)))
                .collect()
        }

        fn warning(&self) -> Option<String> {
            crate::upkeep::status(&self.r.engine)
                .unwrap()
                .limits
                .warning
        }

        fn print(&self, case: &str) {
            println!(
                "budget-case {case}: spend={:?} sent={:?} queued={:?} warning={:?} warned={}",
                self.spend,
                self.sent(),
                self.queued(),
                self.warning(),
                self.r.delivery.state.lock().unwrap().budget_warned
            );
        }
    }

    fn seed_paid_runs(r: &Rig) {
        let today = now_rfc3339();
        for id in PAID_RUNS {
            let run = Run {
                id: id.into(),
                project_id: "proj-1".into(),
                pane_id: "paseo:gone".into(),
                preset_label: None,
                task: format!("paid {id}"),
                baseline: today.clone(),
                marker: String::new(),
                status: "done".into(),
                created_at: today.clone(),
                updated_at: today.clone(),
            };
            r.engine
                .insert_run_with_request(&run, None, Some(&format!("upkeep-proj-1-{id}-1")), None)
                .unwrap();
            r.engine.set_run_route(id, PAID_PROVIDER, None).unwrap();
            r.engine
                .insert_run_result(&waggledance_core::domain::RunResultRow {
                    run_id: Some(id.into()),
                    request_id: Some(format!("upkeep-proj-1-{id}-1")),
                    project_id: "proj-1".into(),
                    schema: Some("bee-verdict/1".into()),
                    digest: format!("d-{id}"),
                    raw: serde_json::json!({
                        "cost_usd": PAID_PER_RUN,
                        "usage": { "cost": { "total": PAID_PER_RUN } },
                        "budget": { "spent_usd": PAID_PER_RUN }
                    })
                    .to_string(),
                    verification: "verified".into(),
                    reasons: "[]".into(),
                    bee_claim: None,
                    received_at: today.clone(),
                    late: false,
                })
                .unwrap();
        }
    }

    async fn budget_tick(limits: LimitsConfig, seeded: bool, busy_upkeep: bool) -> BudgetTick {
        let home = tempfile::tempdir().unwrap();
        let mut config = limited(limits);
        if seeded {
            config.routing.providers = vec![waggledance_core::config::RouteProvider {
                provider: PAID_PROVIDER.into(),
                score: 1.0,
                cost_per_run_usd: PAID_PER_RUN,
                ..Default::default()
            }];
        }
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), config);
        r.delivery.state.lock().unwrap().recovered = true;
        if seeded {
            seed_paid_runs(&r);
        }
        if busy_upkeep {
            occupy(&r, "proj-1", "run-busy", "upkeep-proj-1-z-1");
        }
        let upkeep: Vec<String> = (0..3).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-k{n}-1"));
        }
        r.queue("proj-1", "run-owner-lead", "owner goal one", Some("lead"));
        r.queue("proj-2", "run-owner-cli", "owner goal two", None);
        let owners = vec!["run-owner-lead".to_string(), "run-owner-cli".to_string()];
        r.tick().await;
        let spend = r.engine.spend_since(&day_start_rfc3339()).unwrap();
        BudgetTick {
            r,
            _home: home,
            spend,
            upkeep,
            owners,
        }
    }

    fn budget(usd: f64) -> LimitsConfig {
        LimitsConfig {
            daily_budget_usd: Some(usd),
            ..LimitsConfig::default()
        }
    }

    #[test]
    fn a_known_spend_at_or_over_the_budget_would_hold_upkeep() {
        let none = ActiveLoad::default();
        for (usd, held) in [
            (PAID_SUM - PAID_PER_RUN, true),
            (PAID_SUM, true),
            (PAID_SUM * 2.0, false),
        ] {
            let refused = budget(usd).refusal(&none, "proj-1", true, Spend::Known(PAID_SUM));
            assert_eq!(refused.map(|(cap, _)| cap), held.then_some(Cap::Budget));
            assert_eq!(
                budget(usd).refusal(&none, "proj-1", false, Spend::Known(PAID_SUM)),
                None
            );
        }
    }

    #[tokio::test]
    async fn seeded_cost_data_never_makes_spend_known_through_the_report_rows() {
        let t = budget_tick(budget(PAID_SUM), true, false).await;
        let rows = t.r.engine.store.report_rows(&day_start_rfc3339()).unwrap();
        for id in PAID_RUNS {
            let row = rows.iter().find(|row| row.id == id).unwrap();
            assert_eq!(row.provider.as_deref(), Some(PAID_PROVIDER));
            assert_eq!(row.verification.as_deref(), Some("verified"));
            assert_eq!(row.cost, None, "{id}");
        }
        assert!(rows.iter().all(|row| row.cost.is_none()));
        assert_eq!(t.spend, Spend::Unknown);
    }

    #[tokio::test]
    async fn every_budget_against_seeded_or_absent_cost_sends_owner_and_upkeep_and_warns() {
        let cases = [
            ("under", PAID_SUM - PAID_PER_RUN, true),
            ("equal", PAID_SUM, true),
            ("over", PAID_SUM * 2.0, true),
            ("no-data", PAID_SUM, false),
        ];
        for (case, usd, seeded) in cases {
            let t = budget_tick(budget(usd), seeded, false).await;
            t.print(case);
            assert_eq!(t.spend, Spend::Unknown, "{case}");
            assert_eq!(t.queued(), Vec::<(String, String)>::new(), "{case}");
            assert_eq!(t.sent().len(), 5, "{case}");
            assert!(t.r.delivery.state.lock().unwrap().budget_warned, "{case}");
            let view = crate::upkeep::status(&t.r.engine).unwrap().limits;
            assert_eq!(view.daily_budget_usd, Some(usd), "{case}");
            assert_eq!(view.spent_today_usd, None, "{case}");
            assert_eq!(
                t.warning().as_deref(),
                Some("daily_budget_usd is set but run cost is unknown: budget not enforced"),
                "{case}"
            );
            assert_eq!(t.r.started_tasks().len(), 5, "{case}");
        }
    }

    #[tokio::test]
    async fn over_the_upkeep_cap_with_a_spent_budget_the_header_names_the_cap_and_owners_start() {
        let t = budget_tick(
            LimitsConfig {
                max_active_upkeep: Some(1),
                daily_budget_usd: Some(PAID_SUM - PAID_PER_RUN),
                ..LimitsConfig::default()
            },
            true,
            true,
        )
        .await;
        t.print("over-cap");
        assert_eq!(t.spend, Spend::Unknown);
        let mut sent = t.sent();
        sent.sort();
        assert_eq!(sent, vec!["run-owner-cli", "run-owner-lead"]);
        let queued = t.queued();
        assert_eq!(queued.len(), 3);
        for (id, header) in &queued {
            assert!(id.starts_with("run-up-"), "{id}");
            assert_eq!(
                header, "[waggledance] queued: max_active_upkeep = 1 reached (1 active)",
                "{id}"
            );
            assert!(!header.contains("daily_budget_usd"), "{id}");
        }
        assert!(t.warning().unwrap().contains("unknown"));
    }

    fn now_ms() -> i64 {
        (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
    }

    fn rfc3339_ms(ms: i64) -> String {
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    }

    fn write_agent(r: &Rig, agent: &str, provider: &str, session: &str) {
        let dir = r.delivery.homes.paseo.join("agents").join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "id": agent,
            "provider": provider,
            "persistence": { "provider": provider, "sessionId": session }
        });
        std::fs::write(dir.join(format!("{agent}.json")), record.to_string()).unwrap();
    }

    fn write_pi(r: &Rig, session: &str, events: &[(i64, Option<f64>)]) {
        let dir = r
            .delivery
            .homes
            .pi
            .join("agent")
            .join("sessions")
            .join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = format!(
            "{}\n",
            serde_json::json!({
                "type": "session", "version": 3, "id": session,
                "timestamp": rfc3339_ms(0),
                "cwd": r.engine.get_project("proj-1").unwrap().unwrap().root_path
            })
        );
        for (at, cost) in events {
            let mut usage = serde_json::json!({
                "input": 10, "output": 5, "cacheRead": 0, "cacheWrite": 0, "totalTokens": 15
            });
            if let Some(total) = cost {
                usage["cost"] = serde_json::json!({ "total": total });
            }
            let line = serde_json::json!({
                "type": "message", "id": format!("e{at}"), "timestamp": rfc3339_ms(*at),
                "message": { "role": "assistant", "provider": "hive", "model": "m", "usage": usage }
            });
            text.push_str(&format!("{line}\n"));
        }
        std::fs::write(dir.join(format!("{session}.jsonl")), text).unwrap();
    }

    async fn tick_while_the_runner_writes(r: &Rig, session: &str, inside: &[Option<f64>]) {
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(400);
        let hour = 3_600_000;
        let writer = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let at = now_ms();
            let mut events = vec![(at - hour, Some(5.0)), (at + hour, Some(7.0))];
            events.extend(inside.iter().enumerate().map(|(n, c)| (at + n as i64, *c)));
            write_pi(r, session, &events);
        };
        tokio::join!(r.tick(), writer);
    }

    fn stored_cost(r: &Rig, id: &str) -> Option<f64> {
        let rows = r.engine.store.report_rows("2000-01-01T00:00:00Z").unwrap();
        rows.iter().find(|row| row.id == id).unwrap().cost
    }

    #[tokio::test]
    async fn a_pi_run_costs_the_sum_of_its_own_events_inside_its_window() {
        let r = settled_rig(Config::default());
        write_agent(&r, "agent-1", "pi", "sess-1");
        r.queue("proj-1", "run-a", "task a", Some("lead"));
        tick_while_the_runner_writes(&r, "sess-1", &[Some(0.4), Some(0.6)]).await;
        assert_eq!(r.status("run-a"), "done");
        let cost = stored_cost(&r, "run-a").expect("a known cost");
        assert!((cost - 1.0).abs() < 1e-9, "{cost}");
    }

    #[tokio::test]
    async fn an_event_without_a_cost_in_the_window_makes_the_run_cost_unknown() {
        let r = settled_rig(Config::default());
        write_agent(&r, "agent-1", "pi", "sess-1");
        r.queue("proj-1", "run-a", "task a", Some("lead"));
        tick_while_the_runner_writes(&r, "sess-1", &[Some(0.4), None]).await;
        assert_eq!(r.status("run-a"), "done");
        assert_eq!(stored_cost(&r, "run-a"), None);
    }

    #[tokio::test]
    async fn a_claude_leader_has_no_run_cost_even_beside_a_pi_session_with_costs() {
        let r = settled_rig(Config::default());
        write_agent(&r, "agent-1", "claude", "sess-1");
        r.queue("proj-1", "run-a", "task a", Some("lead"));
        tick_while_the_runner_writes(&r, "sess-1", &[Some(0.4), Some(0.6)]).await;
        assert_eq!(r.status("run-a"), "done");
        assert_eq!(stored_cost(&r, "run-a"), None);
    }

    #[tokio::test]
    async fn two_runs_on_one_session_with_overlapping_windows_count_the_events_once() {
        let r = settled_rig(Config::default());
        for agent in ["agent-1", "agent-2"] {
            write_agent(&r, agent, "pi", "sess-1");
        }
        r.queue("proj-1", "run-a", "task a", Some("lead"));
        r.queue("proj-2", "run-b", "task b", Some("lead"));
        tick_while_the_runner_writes(&r, "sess-1", &[Some(0.4), Some(0.6)]).await;
        let costs = [stored_cost(&r, "run-a"), stored_cost(&r, "run-b")];
        let known: Vec<f64> = costs.iter().flatten().copied().collect();
        assert_eq!(known.len(), 1, "{costs:?}");
        assert!((known[0] - 1.0).abs() < 1e-9, "{costs:?}");
    }

    #[tokio::test]
    async fn a_cost_in_a_result_payload_or_a_mail_body_never_becomes_a_run_cost() {
        let r = settled_rig(Config::default());
        r.queue("proj-1", "run-a", "task a", Some("lead"));
        r.engine
            .insert_run_result(&waggledance_core::domain::RunResultRow {
                run_id: Some("run-a".into()),
                request_id: Some("req-a".into()),
                project_id: "proj-1".into(),
                schema: Some("bee-verdict/1".into()),
                digest: "d-a".into(),
                raw: serde_json::json!({ "cost_usd": 3.2, "usage": { "cost": { "total": 3.2 } } })
                    .to_string(),
                verification: "verified".into(),
                reasons: "[]".into(),
                bee_claim: None,
                received_at: now_rfc3339(),
                late: false,
            })
            .unwrap();
        r.engine
            .insert_inbox_message(
                "lead",
                "run-a",
                "proj-1",
                "result",
                "cost_usd: 3.2 total cost 3.2 USD",
                &now_rfc3339(),
            )
            .unwrap();
        write_agent(&r, "agent-1", "pi", "sess-1");
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(50);
        r.tick().await;
        assert_eq!(r.status("run-a"), "done");
        assert_eq!(stored_cost(&r, "run-a"), None);
        assert_eq!(
            r.engine.spend_since(&day_start_rfc3339()).unwrap(),
            Spend::Unknown
        );
    }

    #[tokio::test]
    async fn a_spend_at_the_budget_from_stored_run_cost_holds_upkeep_and_never_owner_work() {
        let r = settled_rig(limited(budget(1.0)));
        write_agent(&r, "agent-1", "pi", "sess-1");
        queue_upkeep(&r, "proj-1", "run-up-1", "upkeep-proj-1-k1-1");
        tick_while_the_runner_writes(&r, "sess-1", &[Some(0.4), Some(0.6)]).await;
        assert_eq!(r.status("run-up-1"), "done");
        let spend = r.engine.spend_since(&day_start_rfc3339()).unwrap();
        assert!(
            matches!(spend, Spend::Known(v) if (v - 1.0).abs() < 1e-9),
            "{spend:?}"
        );
        queue_upkeep(&r, "proj-1", "run-up-2", "upkeep-proj-1-k2-1");
        r.queue("proj-1", "run-owner", "owner task", Some("lead"));
        r.fake.state.lock().unwrap().run_after = Duration::ZERO;
        r.tick().await;
        assert_eq!(r.status("run-up-2"), "queued");
        assert_ne!(r.status("run-owner"), "queued");
        assert!(held_header(&r, "run-up-2").contains("daily_budget_usd = 1 reached"));
    }

    #[tokio::test]
    async fn a_partly_unknown_spend_below_the_budget_sends_upkeep_and_warns() {
        let r = settled_rig(limited(budget(5.0)));
        write_agent(&r, "agent-1", "pi", "sess-1");
        queue_upkeep(&r, "proj-1", "run-up-1", "upkeep-proj-1-k1-1");
        tick_while_the_runner_writes(&r, "sess-1", &[Some(1.0)]).await;
        queue_upkeep(&r, "proj-1", "run-up-2", "upkeep-proj-1-k2-1");
        r.fake.state.lock().unwrap().run_after = Duration::ZERO;
        r.tick().await;
        assert_eq!(r.status("run-up-2"), "done");
        let spend = r.engine.spend_since(&day_start_rfc3339()).unwrap();
        assert!(
            matches!(spend, Spend::AtLeast(v) if (v - 1.0).abs() < 1e-9),
            "{spend:?}"
        );
        queue_upkeep(&r, "proj-1", "run-up-3", "upkeep-proj-1-k3-1");
        r.tick().await;
        assert_eq!(r.status("run-up-3"), "done");
        assert!(r.delivery.state.lock().unwrap().budget_warned);
    }

    const WG32T_NOT_ENFORCED: &str =
        "daily_budget_usd is set but run cost is unknown: not enforced";

    #[derive(Clone, Default)]
    struct LogSink(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl LogSink {
        fn count(&self, needle: &str) -> usize {
            String::from_utf8_lossy(&self.0.lock().unwrap())
                .matches(needle)
                .count()
        }
    }

    fn capture_logs() -> (LogSink, tracing::subscriber::DefaultGuard) {
        let sink = LogSink::default();
        let writer = sink.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        (sink, tracing::subscriber::set_default(subscriber))
    }

    fn wall_ms() -> i64 {
        i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).unwrap()
    }

    fn stamp(ms: i64) -> String {
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
            .unwrap()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    }

    fn paseo_record(homes: &AgentHomes, agent: &str, provider: &str, session: &str) {
        let dir = homes.paseo.join("agents").join("wg32t");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{agent}.json")),
            format!(
                r#"{{"id":"{agent}","provider":"{provider}","persistence":{{"provider":"{provider}","sessionId":"{session}"}}}}"#
            ),
        )
        .unwrap();
    }

    fn pi_session(homes: &AgentHomes, cwd: &std::path::Path, session: &str, events: &[(i64, f64)]) {
        let dir = homes.pi.join("agent").join("sessions").join("wg32t");
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = format!(
            r#"{{"type":"session","version":3,"id":"{session}","timestamp":"{}","cwd":{}}}"#,
            stamp(events[0].0 - 60_000),
            serde_json::json!(cwd)
        );
        for (at, cost) in events {
            text.push_str(&format!(
                "\n{{\"type\":\"message\",\"timestamp\":\"{}\",\"message\":{{\"role\":\"assistant\",\"usage\":{{\"input\":3,\"output\":2,\"cost\":{{\"total\":{cost}}}}}}}}}",
                stamp(*at)
            ));
        }
        text.push('\n');
        std::fs::write(dir.join(format!("{session}.jsonl")), text).unwrap();
    }

    async fn end_a_run_in(
        r: &Rig,
        n: usize,
        provider: &str,
        cost: f64,
        at_dir: SessionDir,
    ) -> String {
        let cwd = session_dir(r, at_dir);
        let id = format!("run-earlier-{n}");
        let agent = format!("agent-{n}");
        let session = format!("sess-{n}");
        paseo_record(&r.delivery.homes, &agent, provider, &session);
        r.queue_at(
            "proj-1",
            &id,
            &format!("earlier work {n}"),
            Some("lead"),
            &now_rfc3339(),
        );
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(400);
        let runner = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let at = wall_ms();
            pi_session(
                &r.delivery.homes,
                &cwd,
                &session,
                &[(at - 3_600_000, 40.0), (at, cost), (at + 3_600_000, 80.0)],
            );
        };
        tokio::join!(r.tick(), runner);
        let run = r.engine.get_run(&id).unwrap().unwrap();
        assert_eq!(run.status, "done", "{id}");
        assert_eq!(run.pane_id, format!("paseo:{agent}"), "{id}");
        id
    }

    struct BudgetCase {
        r: Rig,
        db: PathBuf,
        _home: tempfile::TempDir,
        earlier: Vec<String>,
        before: Spend,
        upkeep: Vec<String>,
        owners: Vec<String>,
    }

    impl BudgetCase {
        fn sent(&self) -> Vec<String> {
            let mut sent: Vec<String> = self
                .upkeep
                .iter()
                .chain(&self.owners)
                .filter(|id| self.r.status(id) != "queued")
                .cloned()
                .collect();
            sent.sort();
            sent
        }

        fn stored(&self, id: &str) -> Option<f64> {
            rusqlite::Connection::open(&self.db)
                .unwrap()
                .query_row("SELECT cost_usd FROM runs WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .unwrap()
        }

        fn reconcile(&self, case: &str) -> (Option<f64>, i64) {
            let now = time::OffsetDateTime::now_utc();
            let since = (now - time::Duration::days(1))
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap();
            let report = crate::report::build(&self.r.engine, 1, now).unwrap();
            let rows = self.r.engine.store.report_rows(&since).unwrap();
            let conn = rusqlite::Connection::open(&self.db).unwrap();
            for row in &rows {
                let sql: Option<f64> = conn
                    .query_row("SELECT cost_usd FROM runs WHERE id = ?1", [&row.id], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(row.cost, sql, "{case} {}", row.id);
            }
            let scope = "created_at >= ?1 OR updated_at >= ?1";
            let sum: Option<f64> = conn
                .query_row(
                    &format!("SELECT SUM(cost_usd) FROM runs WHERE {scope}"),
                    [&since],
                    |r| r.get(0),
                )
                .unwrap();
            let unknown: i64 = conn
                .query_row(
                    &format!(
                        "SELECT count(*) FROM runs WHERE ({scope}) AND cost_usd IS NULL
                           AND pane_id LIKE 'paseo:%' AND pane_id != 'paseo:pending'
                           AND status NOT IN ('queued', 'working', 'blocked')"
                    ),
                    [&since],
                    |r| r.get(0),
                )
                .unwrap();
            let total = &report["total"];
            match sum {
                Some(sum) => assert_eq!(total["cost"].as_f64(), Some(sum), "{case}"),
                None => assert_eq!(total["cost"], "unknown", "{case}"),
            }
            assert_eq!(total["cost_unknown_runs"].as_i64(), Some(unknown), "{case}");
            println!(
                "wg32t-reconcile {case}: rows={} sql_sum={sum:?} report_cost={} sql_unknown={unknown} report_unknown={}",
                rows.len(),
                total["cost"],
                total["cost_unknown_runs"]
            );
            (sum, unknown)
        }
    }

    async fn budget_case(
        usd: f64,
        runners: &[(&str, f64)],
        noise: bool,
        logs: &LogSink,
    ) -> BudgetCase {
        let runners: Vec<_> = runners
            .iter()
            .map(|(provider, cost)| (*provider, *cost, SessionDir::Root))
            .collect();
        budget_case_in(usd, &runners, noise, logs).await
    }

    async fn budget_case_in(
        usd: f64,
        runners: &[(&str, f64, SessionDir)],
        noise: bool,
        logs: &LogSink,
    ) -> BudgetCase {
        let home = tempfile::tempdir().unwrap();
        let db = db_of(&home);
        let earlier = {
            let r = rig_on(SqliteStore::open(&db).unwrap(), Config::default());
            r.delivery.state.lock().unwrap().recovered = true;
            let mut earlier = Vec::new();
            for (n, (provider, cost, at_dir)) in runners.iter().enumerate() {
                earlier.push(end_a_run_in(&r, n + 1, provider, *cost, *at_dir).await);
            }
            earlier
        };
        budget_tick_after(home, db, earlier, usd, noise, logs).await
    }

    async fn budget_tick_after(
        home: tempfile::TempDir,
        db: PathBuf,
        earlier: Vec<String>,
        usd: f64,
        noise: bool,
        logs: &LogSink,
    ) -> BudgetCase {
        let mut config = limited(budget(usd));
        if noise {
            config.routing.providers = vec![waggledance_core::config::RouteProvider {
                provider: "claude".into(),
                score: 1.0,
                cost_per_run_usd: 5.0,
                ..Default::default()
            }];
        }
        let r = rig_on(SqliteStore::open(&db).unwrap(), config);
        r.delivery.state.lock().unwrap().recovered = true;
        if noise {
            for id in &earlier {
                r.engine
                    .insert_run_result(&waggledance_core::domain::RunResultRow {
                        run_id: Some(id.clone()),
                        request_id: Some(format!("req-{id}")),
                        project_id: "proj-1".into(),
                        schema: Some("bee-verdict/1".into()),
                        digest: format!("noise-{id}"),
                        raw: serde_json::json!({
                            "cost_usd": 5.0,
                            "usage": { "cost": { "total": 5.0 } },
                            "budget": { "spent_usd": 5.0 }
                        })
                        .to_string(),
                        verification: "verified".into(),
                        reasons: "[]".into(),
                        bee_claim: None,
                        received_at: now_rfc3339(),
                        late: false,
                    })
                    .unwrap();
                r.engine
                    .insert_inbox_message(
                        "lead",
                        id,
                        "proj-1",
                        "result",
                        "done. cost_usd: 5.0, total cost 5.00 USD spent today",
                        &now_rfc3339(),
                    )
                    .unwrap();
            }
        }
        let upkeep: Vec<String> = (0..3).map(|n| format!("run-up-{n}")).collect();
        for (n, id) in upkeep.iter().enumerate() {
            queue_upkeep(&r, "proj-1", id, &format!("upkeep-proj-1-wg32t{n}-1"));
        }
        r.queue("proj-1", "run-owner-lead", "owner goal one", Some("lead"));
        r.queue("proj-2", "run-owner-cli", "owner goal two", None);
        let owners = vec!["run-owner-lead".to_string(), "run-owner-cli".to_string()];
        let before = r.engine.spend_since(&day_start_rfc3339()).unwrap();
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        r.tick().await;
        BudgetCase {
            r,
            db,
            _home: home,
            earlier,
            before,
            upkeep,
            owners,
        }
    }

    fn assert_upkeep_held(t: &BudgetCase, header: &str, case: &str) {
        for id in &t.upkeep {
            assert_eq!(t.r.status(id), "queued", "{case} {id}");
            assert_eq!(held_header(&t.r, id), header, "{case} {id}");
        }
        assert_eq!(
            t.sent(),
            vec!["run-owner-cli".to_string(), "run-owner-lead".to_string()],
            "{case}"
        );
        let mut started = t.r.started_tasks();
        started.sort();
        assert_eq!(started, vec!["owner goal one", "owner goal two"], "{case}");
    }

    fn assert_all_sent(t: &BudgetCase, case: &str) {
        assert_eq!(t.sent().len(), 5, "{case}");
        assert_eq!(t.r.started_tasks().len(), 5, "{case}");
        for id in t.upkeep.iter().chain(&t.owners) {
            assert_eq!(held_header(&t.r, id), "", "{case} {id}");
        }
    }

    const KNOWN_PI: [(&str, f64); 2] = [("pi", 1.0), ("pi", 2.0)];

    #[tokio::test]
    async fn wg32t_under_a_known_spend_of_three_a_budget_of_four_sends_upkeep_and_owner_work() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(4.0, &KNOWN_PI, false, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0));
        assert_eq!(t.before, Spend::Known(3.0));
        assert_all_sent(&t, "under");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        let after = t.r.engine.spend_since(&day_start_rfc3339()).unwrap();
        assert_eq!(after, Spend::AtLeast(3.0));
        assert_eq!(t.reconcile("under"), (Some(3.0), 5));
    }

    #[tokio::test]
    async fn wg32t_a_known_spend_equal_to_the_budget_holds_every_upkeep_run_and_sends_owner_work() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(3.0, &KNOWN_PI, false, &logs).await;
        assert_eq!(t.before, Spend::Known(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 3 reached (3 spent today)",
            "equal",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        let view = crate::upkeep::status(&t.r.engine).unwrap().limits;
        assert_eq!(view.warning, None);
        assert_eq!(view.daily_budget_usd, Some(3.0));
        assert_eq!(t.reconcile("equal"), (Some(3.0), 2));
    }

    #[tokio::test]
    async fn wg32t_a_known_spend_over_the_budget_holds_every_upkeep_run_and_sends_owner_work() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(2.0, &KNOWN_PI, false, &logs).await;
        assert_eq!(t.before, Spend::Known(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)",
            "over",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("over"), (Some(3.0), 2));
    }

    #[tokio::test]
    async fn wg32t_a_partly_unknown_spend_below_the_budget_sends_upkeep_and_warns_once() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(2.0, &[("pi", 1.0), ("claude", 0.5)], false, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), None);
        assert_eq!(t.before, Spend::AtLeast(1.0));
        assert_all_sent(&t, "unknown");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
        queue_upkeep(&t.r, "proj-1", "run-up-again", "upkeep-proj-1-wg32t9-1");
        t.r.tick().await;
        assert_ne!(t.r.status("run-up-again"), "queued");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
        let view = crate::upkeep::status(&t.r.engine).unwrap().limits;
        assert_eq!(view.spent_today_usd, None);
        assert_eq!(
            view.warning.as_deref(),
            Some("daily_budget_usd is set but run cost is unknown: budget not enforced")
        );
        assert_eq!(t.reconcile("unknown"), (Some(1.0), 7));
    }

    #[tokio::test]
    async fn wg32t_a_partly_unknown_spend_whose_known_part_is_over_the_budget_holds_upkeep() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(
            2.0,
            &[("pi", 1.0), ("pi", 2.0), ("claude", 0.5)],
            false,
            &logs,
        )
        .await;
        assert_eq!(t.stored(&t.earlier[2]), None);
        assert_eq!(t.before, Spend::AtLeast(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)",
            "at-least-over",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("at-least-over"), (Some(3.0), 3));
    }

    #[tokio::test]
    async fn wg32t_a_payload_cost_a_mail_body_cost_and_a_policy_cost_never_change_the_spend() {
        let (logs, _guard) = capture_logs();
        let t = budget_case(4.0, &KNOWN_PI, true, &logs).await;
        assert_eq!(t.before, Spend::Known(3.0));
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0));
        assert_all_sent(&t, "noise");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        let after = t.r.engine.spend_since(&day_start_rfc3339()).unwrap();
        assert_eq!(after, Spend::AtLeast(3.0));
        assert_eq!(t.reconcile("noise"), (Some(3.0), 5));
    }

    const HOUR_MS: i64 = 3_600_000;

    struct OcRun {
        session: &'static str,
        msgs: Vec<(&'static str, i64, Option<f64>)>,
    }

    fn oc_run(session: &'static str, msgs: &[(&'static str, i64, Option<f64>)]) -> OcRun {
        OcRun {
            session,
            msgs: msgs.to_vec(),
        }
    }

    fn oc_store(homes: &AgentHomes) -> rusqlite::Connection {
        std::fs::create_dir_all(&homes.opencode).unwrap();
        let conn = rusqlite::Connection::open(homes.opencode.join("opencode.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session (id text PRIMARY KEY, project_id text, parent_id text, directory text NOT NULL, title text NOT NULL, time_created integer, time_updated integer);
             CREATE TABLE IF NOT EXISTS message (id text PRIMARY KEY, session_id text NOT NULL, time_created integer NOT NULL, time_updated integer, data text NOT NULL);
             CREATE TABLE IF NOT EXISTS part (id text PRIMARY KEY, message_id text NOT NULL, session_id text NOT NULL, time_created integer NOT NULL, time_updated integer, data text NOT NULL);",
        )
        .unwrap();
        conn
    }

    fn oc_message(
        conn: &rusqlite::Connection,
        id: &str,
        session: &str,
        at: i64,
        cost: Option<f64>,
    ) {
        let mut data = serde_json::json!({
            "role": "assistant",
            "providerID": "anthropic",
            "modelID": "claude-sonnet-5-5",
            "tokens": { "input": 90000, "output": 40000, "reasoning": 5000, "cache": { "read": 700000, "write": 60000 } },
            "time": { "created": at }
        });
        if let Some(cost) = cost {
            data["cost"] = serde_json::json!(cost);
        }
        conn.execute(
            "INSERT INTO message VALUES (?1, ?2, ?3, ?3, ?4)",
            rusqlite::params![id, session, at, data.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO part VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
            rusqlite::params![
                format!("part-{id}"),
                id,
                session,
                at,
                r#"{"type":"tool","tool":"bash"}"#
            ],
        )
        .unwrap();
    }

    async fn end_opencode_runs(r: &Rig, group: &[OcRun], agents: &mut usize) -> Vec<String> {
        let mut ids = Vec::new();
        for (k, run) in group.iter().enumerate() {
            *agents += 1;
            let id = format!("run-oc-{agents}");
            paseo_record(
                &r.delivery.homes,
                &format!("agent-{agents}"),
                "opencode",
                run.session,
            );
            let project = if k % 2 == 0 { "proj-1" } else { "proj-2" };
            r.queue_at(
                project,
                &id,
                &format!("opencode work {agents}"),
                Some("lead"),
                &now_rfc3339(),
            );
            ids.push(id);
        }
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(400);
        let runner = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let at = wall_ms();
            let conn = oc_store(&r.delivery.homes);
            for (id, run) in ids.iter().zip(group) {
                for (n, (session, offset, cost)) in run.msgs.iter().enumerate() {
                    oc_message(&conn, &format!("msg-{id}-{n}"), session, at + offset, *cost);
                }
            }
        };
        tokio::join!(r.tick(), runner);
        for id in &ids {
            let run = r.engine.get_run(id).unwrap().unwrap();
            assert_eq!(run.status, "done", "{id}");
            assert!(
                run.pane_id.starts_with("paseo:agent-"),
                "{id} {}",
                run.pane_id
            );
        }
        ids
    }

    const OC_FOREIGN_DIR: &str = "/elsewhere/other-project";

    async fn oc_case(
        usd: f64,
        sessions: &[(&str, Option<&str>, bool)],
        groups: Vec<Vec<OcRun>>,
        logs: &LogSink,
    ) -> BudgetCase {
        let sessions: Vec<_> = sessions
            .iter()
            .map(|(id, parent, foreign)| {
                let at_dir = if *foreign {
                    SessionDir::Elsewhere
                } else {
                    SessionDir::Root
                };
                (*id, *parent, at_dir)
            })
            .collect();
        oc_case_in(usd, &sessions, groups, logs).await
    }

    async fn oc_case_in(
        usd: f64,
        sessions: &[(&str, Option<&str>, SessionDir)],
        groups: Vec<Vec<OcRun>>,
        logs: &LogSink,
    ) -> BudgetCase {
        let home = tempfile::tempdir().unwrap();
        let db = db_of(&home);
        let earlier = {
            let r = rig_on(SqliteStore::open(&db).unwrap(), Config::default());
            r.delivery.state.lock().unwrap().recovered = true;
            let conn = oc_store(&r.delivery.homes);
            for (id, parent, at_dir) in sessions {
                let dir = session_dir(&r, *at_dir).display().to_string();
                conn.execute(
                    "INSERT INTO session VALUES (?1, 'prj', ?2, ?3, ?4, 0, 0)",
                    rusqlite::params![id, parent, dir, format!("title {id}")],
                )
                .unwrap();
            }
            drop(conn);
            let mut agents = 0;
            let mut earlier = Vec::new();
            for group in &groups {
                earlier.extend(end_opencode_runs(&r, group, &mut agents).await);
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            earlier
        };
        budget_tick_after(home, db, earlier, usd, false, logs).await
    }

    fn oc_two_sessions() -> Vec<Vec<OcRun>> {
        vec![
            vec![oc_run(
                "ses_1",
                &[
                    ("ses_1", -HOUR_MS, Some(40.0)),
                    ("ses_1", 0, Some(1.0)),
                    ("ses_1", HOUR_MS, Some(80.0)),
                ],
            )],
            vec![oc_run(
                "ses_2",
                &[
                    ("ses_2", -HOUR_MS, Some(40.0)),
                    ("ses_2", 0, Some(2.0)),
                    ("ses_2", HOUR_MS, Some(80.0)),
                ],
            )],
        ]
    }

    const OC_OWN: [(&str, Option<&str>, bool); 2] =
        [("ses_1", None, false), ("ses_2", None, false)];

    #[tokio::test]
    async fn wg38t_two_opencode_runs_under_a_budget_of_four_store_their_own_session_cost_and_send_all(
    ) {
        let (logs, _guard) = capture_logs();
        let t = oc_case(4.0, &OC_OWN, oc_two_sessions(), &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0));
        assert_eq!(t.before, Spend::Known(3.0));
        assert_all_sent(&t, "oc-under");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-under"), (Some(3.0), 5));
    }

    #[tokio::test]
    async fn wg38t_an_opencode_spend_equal_to_the_budget_holds_upkeep_and_sends_owner_work() {
        let (logs, _guard) = capture_logs();
        let t = oc_case(3.0, &OC_OWN, oc_two_sessions(), &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0));
        assert_eq!(t.before, Spend::Known(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 3 reached (3 spent today)",
            "oc-equal",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-equal"), (Some(3.0), 2));
    }

    #[tokio::test]
    async fn wg38t_an_opencode_spend_over_the_budget_holds_upkeep_and_sends_owner_work() {
        let (logs, _guard) = capture_logs();
        let t = oc_case(2.0, &OC_OWN, oc_two_sessions(), &logs).await;
        assert_eq!(t.before, Spend::Known(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)",
            "oc-over",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-over"), (Some(3.0), 2));
    }

    #[tokio::test]
    async fn wg38t_a_follow_up_run_on_the_same_session_counts_only_its_own_window() {
        let (logs, _guard) = capture_logs();
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run(
                "ses_1",
                &[("ses_1", 0, Some(2.0)), ("ses_1", HOUR_MS, Some(80.0))],
            )],
        ];
        let t = oc_case(4.0, &OC_OWN, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0));
        assert_eq!(t.before, Spend::Known(3.0));
        assert_all_sent(&t, "oc-reuse");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-reuse"), (Some(3.0), 5));
    }

    #[tokio::test]
    async fn wg38t_two_concurrent_runs_on_one_session_count_its_cost_once() {
        let (logs, _guard) = capture_logs();
        let groups = vec![vec![
            oc_run("ses_1", &[("ses_1", 0, Some(1.0))]),
            oc_run("ses_1", &[("ses_1", 1, Some(2.0))]),
        ]];
        let t = oc_case(4.0, &OC_OWN, groups, &logs).await;
        let mut stored = vec![t.stored(&t.earlier[0]), t.stored(&t.earlier[1])];
        stored.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(stored, vec![None, Some(3.0)]);
        assert_eq!(t.before, Spend::AtLeast(3.0));
        assert_all_sent(&t, "oc-overlap");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
        assert_eq!(t.reconcile("oc-overlap"), (Some(3.0), 6));
    }

    #[tokio::test]
    async fn wg38t_missing_and_out_of_window_sessions_read_unknown_and_the_budget_warns_once() {
        let (logs, _guard) = capture_logs();
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run("ses_none", &[("ses_2", 0, Some(9.0))])],
            vec![oc_run(
                "ses_2",
                &[
                    ("ses_2", -HOUR_MS, Some(40.0)),
                    ("ses_2", HOUR_MS, Some(80.0)),
                ],
            )],
        ];
        let t = oc_case(2.0, &OC_OWN, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), None);
        assert_eq!(t.stored(&t.earlier[2]), None);
        assert_eq!(t.before, Spend::AtLeast(1.0));
        assert_all_sent(&t, "oc-unknown");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
        let view = crate::upkeep::status(&t.r.engine).unwrap().limits;
        assert_eq!(view.spent_today_usd, None);
        assert_eq!(
            view.warning.as_deref(),
            Some("daily_budget_usd is set but run cost is unknown: budget not enforced")
        );
        assert_eq!(t.reconcile("oc-unknown"), (Some(1.0), 7));
    }

    #[tokio::test]
    async fn wg38t_an_unknown_opencode_run_beside_a_known_part_over_the_budget_holds_upkeep() {
        let (logs, _guard) = capture_logs();
        let mut groups = oc_two_sessions();
        groups.push(vec![oc_run("ses_none", &[])]);
        let t = oc_case(2.0, &OC_OWN, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[2]), None);
        assert_eq!(t.before, Spend::AtLeast(3.0));
        assert_upkeep_held(
            &t,
            "[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)",
            "oc-at-least-over",
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-at-least-over"), (Some(3.0), 3));
    }

    #[tokio::test]
    async fn wg38t_a_message_without_cost_reads_unknown_never_zero_or_priced_from_tokens() {
        let (logs, _guard) = capture_logs();
        let sessions = [
            ("ses_1", None, false),
            ("ses_2", None, false),
            ("ses_3", None, false),
        ];
        let groups = vec![
            vec![oc_run(
                "ses_1",
                &[("ses_1", 0, Some(1.0)), ("ses_1", 1, None)],
            )],
            vec![oc_run("ses_2", &[("ses_2", 0, None)])],
            vec![oc_run("ses_3", &[("ses_3", 0, Some(2.0))])],
        ];
        let t = oc_case(4.0, &sessions, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), None);
        assert_eq!(t.stored(&t.earlier[1]), None);
        assert_eq!(t.stored(&t.earlier[2]), Some(2.0));
        assert_eq!(t.before, Spend::AtLeast(2.0));
        assert_all_sent(&t, "oc-no-cost");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
        assert_eq!(t.reconcile("oc-no-cost"), (Some(2.0), 7));
    }

    #[tokio::test]
    async fn wg38t_probe_foreign_session() {
        let (logs, _guard) = capture_logs();
        let sessions = [("ses_1", None, false), ("ses_far", None, true)];
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run("ses_far", &[("ses_far", 0, Some(2.0))])],
        ];
        let t = oc_case(2.0, &sessions, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.stored(&t.earlier[1]), None);
        assert_eq!(t.before, Spend::AtLeast(1.0));
        assert_all_sent(&t, "oc-foreign");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1);
    }

    #[tokio::test]
    async fn wg38t_a_child_session_cost_is_not_counted_on_its_parent_run() {
        let (logs, _guard) = capture_logs();
        let sessions = [("ses_1", None, false), ("ses_c", Some("ses_1"), false)];
        let groups = vec![vec![oc_run(
            "ses_1",
            &[("ses_1", 0, Some(1.0)), ("ses_c", 1, Some(5.0))],
        )]];
        let t = oc_case(2.0, &sessions, groups, &logs).await;
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0));
        assert_eq!(t.before, Spend::Known(1.0));
        assert_all_sent(&t, "oc-child");
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0);
        assert_eq!(t.reconcile("oc-child"), (Some(1.0), 5));
    }

    #[derive(Clone, Copy, Debug)]
    enum SessionDir {
        Root,
        Elsewhere,
        OtherProject,
        Sibling,
        Subdir,
        Worktree,
        WorktreeSubdir,
        #[cfg(unix)]
        Gone,
        #[cfg(unix)]
        GoneWorktree,
        #[cfg(unix)]
        LinkToRoot,
        #[cfg(unix)]
        LinkedRootReal,
        #[cfg(unix)]
        LinkedRootWorktree,
        #[cfg(unix)]
        LinkedRootGone,
        #[cfg(unix)]
        DotDotGone,
        #[cfg(unix)]
        DotDotDeeper,
        #[cfg(unix)]
        DotDotInside,
        #[cfg(unix)]
        LinkedRootDotDot,
        #[cfg(unix)]
        LinkedRootGoneWorktree,
        #[cfg(unix)]
        LinkOutDotDotGone,
        #[cfg(unix)]
        LinkOutDotDotProject,
        #[cfg(unix)]
        LinkInDotDotGone,
        #[cfg(unix)]
        DotDotSiblingLink,
        #[cfg(unix)]
        DotDotSiblingLinkSub,
        #[cfg(unix)]
        DotDotLinkOutWorktree,
        #[cfg(unix)]
        DdSiblingLinkGoneBelow,
        #[cfg(unix)]
        DdLinkOut,
        #[cfg(unix)]
        DdLinkOutBack,
        #[cfg(unix)]
        DdLinkSubBack,
        #[cfg(unix)]
        DdLinkSubUp,
        #[cfg(unix)]
        DdLinkOutSub,
        #[cfg(unix)]
        DdChain,
        #[cfg(unix)]
        DdChainWorktree,
        #[cfg(unix)]
        DdDangling,
        #[cfg(unix)]
        DdDanglingWorktree,
        #[cfg(unix)]
        DdTwoUpLinkOutWorktree,
        #[cfg(unix)]
        DdSub,
        #[cfg(unix)]
        DdRealWorktreeSub,
        #[cfg(unix)]
        DdLinkBack,
        #[cfg(unix)]
        W45LinkOutBack,
        #[cfg(unix)]
        W45LinkSubBack,
        #[cfg(unix)]
        W45LinkSubUp,
        #[cfg(unix)]
        W45LinkSubHome,
        #[cfg(unix)]
        W45LinkBackUp,
        #[cfg(unix)]
        W45ChainUp,
        #[cfg(unix)]
        W45ChainBackUp,
        #[cfg(unix)]
        W45DanglingUp,
        #[cfg(unix)]
        W45LoopUp,
        #[cfg(unix)]
        W45TwoUp,
        #[cfg(unix)]
        W45DeepTwoUpHome,
        #[cfg(unix)]
        W45SlashUp,
        #[cfg(unix)]
        W45SiblingWtUp,
        #[cfg(unix)]
        LinkOut,
        #[cfg(unix)]
        LinkOutGone,
        #[cfg(unix)]
        LinkedRootGoneWorktreeBare,
        #[cfg(unix)]
        LinkOutSlash,
        #[cfg(unix)]
        LinkedRootGoneSlash,
        RootSlash,
        SubdirSlash,
        WorktreeSlash,
        OtherProjectSlash,
        InsideNestedRoot,
        InOuterProject,
        #[cfg(unix)]
        RelativeIntoRoot,
        #[cfg(unix)]
        LinkOutWorktree,
        #[cfg(unix)]
        LinkOutWorktreeGone,
        #[cfg(unix)]
        ChainOut,
        #[cfg(unix)]
        ChainOutGone,
        #[cfg(unix)]
        ChainOutWorktree,
        #[cfg(unix)]
        ChainOutWorktreeGone,
        #[cfg(unix)]
        ChainViaOutsideWorktree,
        #[cfg(unix)]
        ChainViaOutsideWorktreeGone,
        #[cfg(unix)]
        ChainBackInWorktree,
        #[cfg(unix)]
        ChainBackInWorktreeGone,
        #[cfg(unix)]
        LinkInWorktree,
        #[cfg(unix)]
        LinkInWorktreeGone,
        #[cfg(unix)]
        LinkBackInWorktree,
        #[cfg(unix)]
        LinkBackInWorktreeGone,
        #[cfg(unix)]
        SiblingWorktreeLink,
        #[cfg(unix)]
        SiblingWorktreeLinkSub,
        #[cfg(unix)]
        DanglingLink,
        #[cfg(unix)]
        DanglingLinkSub,
        #[cfg(unix)]
        LoopLink,
        #[cfg(unix)]
        LoopLinkSub,
        WtRoot,
        WtRootSub,
        #[cfg(unix)]
        SiblingWorktreeLinkGone,
        #[cfg(unix)]
        DanglingSiblingWorktree,
        #[cfg(unix)]
        DanglingSiblingWorktreeSub,
        #[cfg(unix)]
        DanglingInsideRoot,
        #[cfg(unix)]
        DanglingInsideRootSub,
        #[cfg(unix)]
        UnreadableLink,
        #[cfg(unix)]
        LoopSiblingWorktree,
        #[cfg(unix)]
        GoneDeep,
        #[cfg(unix)]
        LinkOutWorktreeBare,
        WtRootGone,
        WtRootFoldedInside,
        WtRootDoubled,
        WtRootOriginal,
        WtRootPeer,
        DoubleWorktree,
        DoubleWorktreeGone,
        DoubleWorktreeOfOther,
        DoubleWorktreeOtherFirst,
        WorktreeInWorktree,
        WorktreeInOtherWorktree,
        NestedInsideRoot,
        Relative,
        Empty,
    }

    fn session_dir(r: &Rig, at_dir: SessionDir) -> PathBuf {
        let base = r._dir.path();
        let root = base.join("proj-1");
        let (dir, exists) = match at_dir {
            SessionDir::Root => (root, true),
            SessionDir::Elsewhere => (PathBuf::from(OC_FOREIGN_DIR), false),
            SessionDir::OtherProject => (base.join("proj-2"), true),
            SessionDir::Sibling => (base.join("proj-1-other"), true),
            SessionDir::Subdir => (root.join("crates").join("x"), true),
            SessionDir::Worktree => (base.join("proj-1--wt--feat"), true),
            SessionDir::WorktreeSubdir => (base.join("proj-1--wt--feat").join("crates"), true),
            #[cfg(unix)]
            SessionDir::Gone => (root.join("removed"), false),
            #[cfg(unix)]
            SessionDir::GoneWorktree => (base.join("proj-1--wt--gone"), false),
            #[cfg(unix)]
            SessionDir::LinkToRoot => {
                let alias = base.join("alias");
                if !alias.exists() {
                    std::os::unix::fs::symlink(&root, &alias).unwrap();
                }
                (alias, false)
            }
            #[cfg(unix)]
            SessionDir::LinkedRootReal => (link_the_root(r), true),
            #[cfg(unix)]
            SessionDir::LinkedRootWorktree => {
                link_the_root(r);
                (base.join("proj-1-link--wt--feat"), true)
            }
            #[cfg(unix)]
            SessionDir::LinkedRootGone => {
                link_the_root(r);
                (base.join("proj-1-link").join("removed"), false)
            }
            #[cfg(unix)]
            SessionDir::DotDotGone => (root.join("..").join("proj-2").join("removed"), false),
            #[cfg(unix)]
            SessionDir::DotDotDeeper => (
                root.join("gone")
                    .join("..")
                    .join("..")
                    .join("proj-2")
                    .join("removed"),
                false,
            ),
            #[cfg(unix)]
            SessionDir::DotDotInside => (root.join("gone").join("..").join("kept"), false),
            #[cfg(unix)]
            SessionDir::LinkedRootDotDot => {
                link_the_root(r);
                (
                    base.join("proj-1-link")
                        .join("..")
                        .join("proj-2")
                        .join("removed"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::LinkedRootGoneWorktree => {
                link_the_root(r);
                (base.join("proj-1-link--wt--gone").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::LinkOutDotDotGone => (
                link_inside(r, "link-out", &base.join("proj-2"))
                    .join("..")
                    .join("y"),
                false,
            ),
            #[cfg(unix)]
            SessionDir::LinkOutDotDotProject => (
                link_inside(r, "link-out", &base.join("proj-2"))
                    .join("..")
                    .join("proj-2")
                    .join("removed"),
                false,
            ),
            #[cfg(unix)]
            SessionDir::LinkInDotDotGone => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                (
                    link_inside(r, "link-in", &root.join("sub"))
                        .join("..")
                        .join("y"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DotDotSiblingLink => {
                std::fs::create_dir_all(base.join("proj-2").join("x")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (
                    root.join("gone")
                        .join("..")
                        .join("..")
                        .join("proj-1--wt--f"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DotDotSiblingLinkSub => {
                std::fs::create_dir_all(base.join("proj-2").join("x")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (
                    root.join("gone")
                        .join("..")
                        .join("..")
                        .join("proj-1--wt--f")
                        .join("x"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DotDotLinkOutWorktree => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_at(&root.join("link-out--wt--g"), &base.join("proj-2"));
                (root.join("gone").join("..").join("link-out--wt--g"), false)
            }
            #[cfg(unix)]
            SessionDir::DdSiblingLinkGoneBelow => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (
                    root.join("gone")
                        .join("..")
                        .join("..")
                        .join("proj-1--wt--f")
                        .join("gone-below"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdLinkOut => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_inside(r, "link-out", &base.join("proj-2"));
                (root.join("gone").join("..").join("link-out"), false)
            }
            #[cfg(unix)]
            SessionDir::DdLinkOutBack => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_inside(r, "link-out", &base.join("proj-2"));
                (
                    root.join("gone")
                        .join("..")
                        .join("link-out")
                        .join("..")
                        .join("proj-2")
                        .join("x"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdLinkSubBack => {
                std::fs::create_dir_all(base.join("proj-2").join("sub")).unwrap();
                link_inside(r, "link-sub", &base.join("proj-2").join("sub"));
                (
                    root.join("gone")
                        .join("..")
                        .join("link-sub")
                        .join("..")
                        .join("x"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdLinkSubUp => {
                std::fs::create_dir_all(base.join("proj-2").join("sub")).unwrap();
                link_inside(r, "link-sub", &base.join("proj-2").join("sub"));
                (
                    root.join("gone").join("..").join("link-sub").join(".."),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdLinkOutSub => {
                std::fs::create_dir_all(base.join("proj-2").join("x")).unwrap();
                link_inside(r, "link-out", &base.join("proj-2"));
                (
                    root.join("gone").join("..").join("link-out").join("x"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdChain => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                chain_out(r);
                (root.join("gone").join("..").join("chain-1"), false)
            }
            #[cfg(unix)]
            SessionDir::DdChainWorktree => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_inside(r, "chain-2", &base.join("proj-2"));
                link_inside(r, "chain-1--wt--c", &root.join("chain-2"));
                (root.join("gone").join("..").join("chain-1--wt--c"), false)
            }
            #[cfg(unix)]
            SessionDir::DdDangling => {
                link_inside(r, "dangling", &base.join("proj-2").join("gone"));
                (root.join("gone").join("..").join("dangling"), false)
            }
            #[cfg(unix)]
            SessionDir::DdDanglingWorktree => {
                link_inside(r, "dangling--wt--d", &base.join("proj-2").join("gone"));
                (root.join("gone").join("..").join("dangling--wt--d"), false)
            }
            #[cfg(unix)]
            SessionDir::DdTwoUpLinkOutWorktree => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_at(&root.join("link-out--wt--g"), &base.join("proj-2"));
                (
                    root.join("a")
                        .join("b")
                        .join("..")
                        .join("..")
                        .join("link-out--wt--g"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdSub => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                (root.join("gone").join("..").join("sub"), false)
            }
            #[cfg(unix)]
            SessionDir::DdRealWorktreeSub => {
                std::fs::create_dir_all(base.join("proj-1--wt--real")).unwrap();
                (
                    root.join("gone")
                        .join("..")
                        .join("..")
                        .join("proj-1--wt--real")
                        .join("x"),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::DdLinkBack => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                link_inside(r, "link-back", &root.join("sub"));
                (root.join("gone").join("..").join("link-back"), false)
            }
            #[cfg(unix)]
            SessionDir::W45LinkOutBack => {
                w45_links(r);
                (w45_gone(r, &["link-out", "..", "proj-2", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45LinkSubBack => {
                w45_links(r);
                (w45_gone(r, &["link-sub", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45LinkSubUp => {
                w45_links(r);
                (w45_gone(r, &["link-sub", ".."]), false)
            }
            #[cfg(unix)]
            SessionDir::W45LinkSubHome => {
                w45_links(r);
                (w45_gone(r, &["link-sub", "..", "..", "proj-1", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45LinkBackUp => {
                w45_links(r);
                (w45_gone(r, &["link-back", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45ChainUp => {
                std::fs::create_dir_all(base.join("proj-2").join("sub")).unwrap();
                link_inside(r, "w45-c2", &base.join("proj-2").join("sub"));
                link_inside(r, "w45-c1", &root.join("w45-c2"));
                (w45_gone(r, &["w45-c1", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45ChainBackUp => {
                std::fs::create_dir_all(root.join("sub").join("deep")).unwrap();
                link_at(&base.join("w45-hop"), &root.join("sub").join("deep"));
                link_inside(r, "w45-b1", &base.join("w45-hop"));
                (w45_gone(r, &["w45-b1", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45DanglingUp => {
                link_inside(r, "dangling", &base.join("proj-2").join("gone"));
                (w45_gone(r, &["dangling", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45LoopUp => {
                loop_inside(r);
                (w45_gone(r, &["loop-a", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45TwoUp => {
                w45_links(r);
                (w45_gone(r, &["link-sub", "..", "..", "proj-2", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45DeepTwoUpHome => {
                std::fs::create_dir_all(base.join("proj-2").join("a").join("b")).unwrap();
                link_inside(r, "link-deep", &base.join("proj-2").join("a").join("b"));
                (
                    w45_gone(r, &["link-deep", "..", "..", "proj-1", "x"]),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::W45SlashUp => {
                link_inside(r, "link-slash", std::path::Path::new("/"));
                (w45_gone(r, &["link-slash", "..", "x"]), false)
            }
            #[cfg(unix)]
            SessionDir::W45SiblingWtUp => {
                std::fs::create_dir_all(base.join("proj-2").join("deep")).unwrap();
                link_at(
                    &base.join("proj-1--wt--f"),
                    &base.join("proj-2").join("deep"),
                );
                (
                    w45_gone(r, &["..", "proj-1--wt--f", "..", "proj-1", "x"]),
                    false,
                )
            }
            #[cfg(unix)]
            SessionDir::LinkOut => (
                link_inside(r, "link-out", &base.join("proj-2")).join("x"),
                true,
            ),
            #[cfg(unix)]
            SessionDir::LinkOutGone => (
                link_inside(r, "link-out", &base.join("proj-2")).join("gone"),
                false,
            ),
            #[cfg(unix)]
            SessionDir::LinkedRootGoneWorktreeBare => {
                link_the_root(r);
                (base.join("proj-1-link--wt--gone"), false)
            }
            #[cfg(unix)]
            SessionDir::LinkOutSlash => (
                link_inside(r, "link-out", &base.join("proj-2"))
                    .join("x")
                    .join(""),
                true,
            ),
            #[cfg(unix)]
            SessionDir::LinkedRootGoneSlash => {
                link_the_root(r);
                (base.join("proj-1-link").join("removed").join(""), false)
            }
            SessionDir::RootSlash => (root.join(""), true),
            SessionDir::SubdirSlash => (root.join("crates").join("x").join(""), true),
            SessionDir::WorktreeSlash => (base.join("proj-1--wt--feat").join(""), true),
            SessionDir::OtherProjectSlash => (base.join("proj-2").join(""), true),
            SessionDir::InsideNestedRoot => {
                register_proj_2(r, base.to_path_buf());
                (root.join("x"), true)
            }
            SessionDir::InOuterProject => {
                register_proj_2(r, base.to_path_buf());
                (base.join("proj-2").join("x"), true)
            }
            #[cfg(unix)]
            SessionDir::LinkOutWorktree => {
                link_inside(r, "link-out", &base.join("proj-2"));
                (root.join("link-out--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::LinkOutWorktreeGone => {
                link_inside(r, "link-out", &base.join("proj-2"));
                (root.join("link-out--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::ChainOut => (chain_out(r).join("x"), true),
            #[cfg(unix)]
            SessionDir::ChainOutGone => (chain_out(r).join("gone"), false),
            #[cfg(unix)]
            SessionDir::ChainOutWorktree => {
                chain_out(r);
                (root.join("chain-1--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::ChainOutWorktreeGone => {
                chain_out(r);
                (root.join("chain-1--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::ChainViaOutsideWorktree => {
                link_at(&base.join("hop-out"), &base.join("proj-2"));
                link_inside(r, "via-out", &base.join("hop-out"));
                (root.join("via-out--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::ChainViaOutsideWorktreeGone => {
                link_at(&base.join("hop-out"), &base.join("proj-2"));
                link_inside(r, "via-out", &base.join("hop-out"));
                (root.join("via-out--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::ChainBackInWorktree => {
                chain_back_in(r);
                (root.join("back-1--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::ChainBackInWorktreeGone => {
                chain_back_in(r);
                (root.join("back-1--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::LinkInWorktree => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                link_inside(r, "link-in", &root.join("sub"));
                (root.join("link-in--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::LinkInWorktreeGone => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                link_inside(r, "link-in", &root.join("sub"));
                (root.join("link-in--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::LinkBackInWorktree => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                link_at(&base.join("back-out"), &root.join("sub"));
                (base.join("back-out--wt--f"), true)
            }
            #[cfg(unix)]
            SessionDir::LinkBackInWorktreeGone => {
                std::fs::create_dir_all(root.join("sub")).unwrap();
                link_at(&base.join("back-out"), &root.join("sub"));
                (base.join("back-out--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::SiblingWorktreeLink => {
                std::fs::create_dir_all(base.join("proj-2").join("x")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (base.join("proj-1--wt--f"), false)
            }
            #[cfg(unix)]
            SessionDir::SiblingWorktreeLinkSub => {
                std::fs::create_dir_all(base.join("proj-2").join("x")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (base.join("proj-1--wt--f").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingLink => {
                link_inside(r, "dangling", &base.join("proj-2").join("gone"));
                (root.join("dangling"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingLinkSub => {
                link_inside(r, "dangling", &base.join("proj-2").join("gone"));
                (root.join("dangling").join("y"), false)
            }
            #[cfg(unix)]
            SessionDir::LoopLink => {
                loop_inside(r);
                (root.join("loop-a"), false)
            }
            #[cfg(unix)]
            SessionDir::LoopLinkSub => {
                loop_inside(r);
                (root.join("loop-a").join("z"), false)
            }
            SessionDir::WtRoot => (wt_root(r), true),
            SessionDir::WtRootSub => (wt_root(r).join("sub"), true),
            #[cfg(unix)]
            SessionDir::SiblingWorktreeLinkGone => {
                std::fs::create_dir_all(base.join("proj-2")).unwrap();
                link_at(&base.join("proj-1--wt--f"), &base.join("proj-2"));
                (base.join("proj-1--wt--f").join("gone"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingSiblingWorktree => {
                link_at(&base.join("proj-1--wt--g"), &base.join("nowhere"));
                (base.join("proj-1--wt--g"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingSiblingWorktreeSub => {
                link_at(&base.join("proj-1--wt--g"), &base.join("nowhere"));
                (base.join("proj-1--wt--g").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingInsideRoot => {
                link_inside(r, "dangling-in", &root.join("missing"));
                (root.join("dangling-in"), false)
            }
            #[cfg(unix)]
            SessionDir::DanglingInsideRootSub => {
                link_inside(r, "dangling-in", &root.join("missing"));
                (root.join("dangling-in").join("y"), false)
            }
            #[cfg(unix)]
            SessionDir::UnreadableLink => {
                use std::os::unix::fs::PermissionsExt;
                let locked = root.join("locked");
                std::fs::create_dir_all(&locked).unwrap();
                link_inside(r, "unreadable", &locked.join("inner"));
                std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
                (root.join("unreadable"), false)
            }
            #[cfg(unix)]
            SessionDir::LoopSiblingWorktree => {
                link_at(&base.join("proj-1--wt--l"), &base.join("hop-l"));
                link_at(&base.join("hop-l"), &base.join("proj-1--wt--l"));
                (base.join("proj-1--wt--l").join("x"), false)
            }
            #[cfg(unix)]
            SessionDir::GoneDeep => (root.join("removed").join("z"), false),
            #[cfg(unix)]
            SessionDir::LinkOutWorktreeBare => {
                link_inside(r, "link-out", &base.join("proj-2"));
                (root.join("link-out--wt--f"), false)
            }
            SessionDir::WtRootGone => (wt_root(r).join("gone"), false),
            SessionDir::WtRootFoldedInside => (wt_root(r).join("sub--wt--x"), true),
            SessionDir::WtRootDoubled => {
                wt_root(r);
                (base.join("proj-1--wt--a--wt--b"), true)
            }
            SessionDir::WtRootOriginal => {
                wt_root(r);
                (root, true)
            }
            SessionDir::WtRootPeer => {
                wt_root(r);
                (base.join("proj-1--wt--b"), true)
            }
            SessionDir::DoubleWorktree => (base.join("proj-1--wt--a--wt--b"), true),
            SessionDir::DoubleWorktreeGone => (base.join("proj-1--wt--a--wt--b").join("x"), false),
            SessionDir::DoubleWorktreeOfOther => (base.join("proj-2--wt--a--wt--b"), true),
            SessionDir::DoubleWorktreeOtherFirst => (base.join("proj-2--wt--proj-1--wt--b"), true),
            SessionDir::WorktreeInWorktree => {
                (base.join("proj-1--wt--a").join("inner--wt--b"), true)
            }
            SessionDir::WorktreeInOtherWorktree => {
                (base.join("proj-2--wt--a").join("proj-1--wt--b"), true)
            }
            SessionDir::NestedInsideRoot => {
                register_proj_2(r, root.join("nested"));
                (root.join("nested").join("x"), true)
            }
            #[cfg(unix)]
            SessionDir::RelativeIntoRoot => {
                let up: PathBuf = std::iter::repeat_n("..", 64).collect();
                (up.join(root.strip_prefix("/").unwrap()).join("x"), true)
            }
            SessionDir::Relative => (PathBuf::from("crates").join("x"), false),
            SessionDir::Empty => (PathBuf::new(), false),
        };
        if exists {
            std::fs::create_dir_all(&dir).unwrap();
        }
        dir
    }

    #[cfg(unix)]
    fn link_the_root(r: &Rig) -> PathBuf {
        let root = r._dir.path().join("proj-1");
        let link = r._dir.path().join("proj-1-link");
        if !link.exists() {
            std::os::unix::fs::symlink(&root, &link).unwrap();
            let mut project = r.engine.get_project("proj-1").unwrap().unwrap();
            project.root_path = link;
            r.engine.store.upsert_project(&project).unwrap();
        }
        root
    }

    #[cfg(unix)]
    fn link_at(link: &std::path::Path, target: &std::path::Path) {
        if link.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(target, link).unwrap();
        }
    }

    #[cfg(unix)]
    fn w45_links(r: &Rig) {
        let base = r._dir.path();
        let root = base.join("proj-1");
        std::fs::create_dir_all(base.join("proj-2").join("sub")).unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        link_inside(r, "link-out", &base.join("proj-2"));
        link_inside(r, "link-sub", &base.join("proj-2").join("sub"));
        link_inside(r, "link-back", &root.join("sub"));
    }

    #[cfg(unix)]
    fn w45_gone(r: &Rig, tail: &[&str]) -> PathBuf {
        let mut dir = r._dir.path().join("proj-1").join("gone").join("..");
        for part in tail {
            dir.push(part);
        }
        dir
    }

    #[cfg(unix)]
    fn chain_out(r: &Rig) -> PathBuf {
        let base = r._dir.path();
        link_inside(r, "chain-2", &base.join("proj-2"));
        link_inside(r, "chain-1", &base.join("proj-1").join("chain-2"))
    }

    #[cfg(unix)]
    fn chain_back_in(r: &Rig) -> PathBuf {
        let base = r._dir.path();
        std::fs::create_dir_all(base.join("proj-1").join("sub")).unwrap();
        link_at(&base.join("hop-in"), &base.join("proj-1").join("sub"));
        link_inside(r, "back-1", &base.join("hop-in"))
    }

    #[cfg(unix)]
    fn loop_inside(r: &Rig) {
        let root = r._dir.path().join("proj-1");
        let (a, b) = (root.join("loop-a"), root.join("loop-b"));
        if a.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(&b, &a).unwrap();
            std::os::unix::fs::symlink(&a, &b).unwrap();
        }
    }

    fn wt_root(r: &Rig) -> PathBuf {
        let root = r._dir.path().join("proj-1--wt--a");
        std::fs::create_dir_all(&root).unwrap();
        let mut project = r.engine.get_project("proj-1").unwrap().unwrap();
        project.root_path = root.clone();
        r.engine.store.upsert_project(&project).unwrap();
        root
    }

    fn register_proj_2(r: &Rig, root: PathBuf) {
        std::fs::create_dir_all(&root).unwrap();
        let mut project = r.engine.get_project("proj-2").unwrap().unwrap();
        project.root_path = root;
        r.engine.store.upsert_project(&project).unwrap();
    }

    #[cfg(unix)]
    fn link_inside(r: &Rig, name: &str, target: &std::path::Path) -> PathBuf {
        let link = r._dir.path().join("proj-1").join(name);
        if link.symlink_metadata().is_err() {
            std::os::unix::fs::symlink(target, &link).unwrap();
        }
        link
    }

    async fn wg38t2_opencode(at_dir: SessionDir, logs: &LogSink) -> BudgetCase {
        let sessions = [("ses_1", None, SessionDir::Root), ("ses_x", None, at_dir)];
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run("ses_x", &[("ses_x", 0, Some(2.0))])],
        ];
        oc_case_in(2.0, &sessions, groups, logs).await
    }

    async fn wg38t2_pi(at_dir: SessionDir, logs: &LogSink) -> BudgetCase {
        let runners = [("pi", 1.0, SessionDir::Root), ("pi", 2.0, at_dir)];
        budget_case_in(2.0, &runners, false, logs).await
    }

    fn assert_foreign(t: &BudgetCase, logs: &LogSink, case: &str) {
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0), "{case}");
        assert_eq!(t.stored(&t.earlier[1]), None, "{case}");
        assert_eq!(t.before, Spend::AtLeast(1.0), "{case}");
        assert_all_sent(t, case);
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 1, "{case}");
    }

    fn assert_local(t: &BudgetCase, logs: &LogSink, case: &str) {
        assert_eq!(t.stored(&t.earlier[0]), Some(1.0), "{case}");
        assert_eq!(t.stored(&t.earlier[1]), Some(2.0), "{case}");
        assert_eq!(t.before, Spend::Known(3.0), "{case}");
        assert_upkeep_held(
            t,
            "[waggledance] queued: daily_budget_usd = 2 reached (3 spent today)",
            case,
        );
        assert_eq!(logs.count(WG32T_NOT_ENFORCED), 0, "{case}");
    }

    const WG38T2_FOREIGN: [SessionDir; 3] = [
        SessionDir::OtherProject,
        SessionDir::Sibling,
        SessionDir::Elsewhere,
    ];

    const WG38T2_LOCAL: [SessionDir; 3] = [
        SessionDir::Subdir,
        SessionDir::Worktree,
        SessionDir::WorktreeSubdir,
    ];

    #[tokio::test]
    async fn wg38t2_an_opencode_session_in_another_project_or_a_prefix_sibling_stores_null_and_warns(
    ) {
        for at_dir in WG38T2_FOREIGN {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
        }
    }

    #[tokio::test]
    async fn wg38t2_a_pi_session_in_another_project_or_a_prefix_sibling_stores_null_and_warns() {
        for at_dir in WG38T2_FOREIGN {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[tokio::test]
    async fn wg38t2_an_opencode_session_in_a_subdirectory_or_worktree_keeps_its_cost() {
        for at_dir in WG38T2_LOCAL {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("opencode {at_dir:?}"));
        }
    }

    #[tokio::test]
    async fn wg38t2_a_pi_session_in_a_subdirectory_or_worktree_keeps_its_cost() {
        for at_dir in WG38T2_LOCAL {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[cfg(unix)]
    const WG38T2_LINKED_OR_GONE: [SessionDir; 4] = [
        SessionDir::Gone,
        SessionDir::GoneWorktree,
        SessionDir::LinkToRoot,
        SessionDir::LinkedRootReal,
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg38t2_a_removed_or_symlinked_session_directory_of_the_project_keeps_its_cost() {
        for at_dir in WG38T2_LINKED_OR_GONE {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("opencode {at_dir:?}"));
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg38t2_repro_a_worktree_of_a_symlinked_root_keeps_its_cost() {
        let (logs, _guard) = capture_logs();
        let t = wg38t2_pi(SessionDir::LinkedRootWorktree, &logs).await;
        assert_local(&t, &logs, "pi LinkedRootWorktree");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg38t2_repro_a_removed_directory_under_a_symlinked_root_keeps_its_cost() {
        let (logs, _guard) = capture_logs();
        let t = wg38t2_pi(SessionDir::LinkedRootGone, &logs).await;
        assert_local(&t, &logs, "pi LinkedRootGone");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg38t2_repro_a_removed_dot_dot_path_into_another_project_stores_null() {
        let (logs, _guard) = capture_logs();
        let t = wg38t2_opencode(SessionDir::DotDotGone, &logs).await;
        assert_foreign(&t, &logs, "opencode DotDotGone");
    }

    #[cfg(unix)]
    const WG40T_LOCAL: [SessionDir; 5] = [
        SessionDir::LinkedRootWorktree,
        SessionDir::LinkedRootGone,
        SessionDir::LinkedRootGoneWorktree,
        SessionDir::DotDotInside,
        SessionDir::LinkInDotDotGone,
    ];

    #[cfg(unix)]
    const WG40T_FOREIGN: [SessionDir; 5] = [
        SessionDir::DotDotGone,
        SessionDir::DotDotDeeper,
        SessionDir::LinkedRootDotDot,
        SessionDir::LinkOutDotDotGone,
        SessionDir::LinkOutDotDotProject,
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg40t_a_symlinked_root_or_a_dot_dot_spelling_that_stays_in_the_project_keeps_its_cost()
    {
        for at_dir in WG40T_LOCAL {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("opencode {at_dir:?}"));
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_local(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg40t_a_dot_dot_spelling_that_really_leaves_the_project_stores_null() {
        for at_dir in WG40T_FOREIGN {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[tokio::test]
    async fn wg40t_a_relative_or_empty_session_directory_stores_null() {
        for at_dir in [SessionDir::Relative, SessionDir::Empty] {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg40t_repro_a_symlink_inside_the_root_into_another_project_stores_null() {
        for at_dir in [SessionDir::LinkOut, SessionDir::LinkOutGone] {
            let (logs, _guard) = capture_logs();
            let t = wg38t2_opencode(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("opencode {at_dir:?}"));
            let (logs, _guard) = capture_logs();
            let t = wg38t2_pi(at_dir, &logs).await;
            assert_foreign(&t, &logs, &format!("pi {at_dir:?}"));
        }
    }

    #[cfg(unix)]
    const WG41T_LOCAL_UNIX: [SessionDir; 2] = [
        SessionDir::LinkedRootGoneWorktreeBare,
        SessionDir::LinkedRootGoneSlash,
    ];

    const WG41T_LOCAL: [SessionDir; 5] = [
        SessionDir::RootSlash,
        SessionDir::SubdirSlash,
        SessionDir::WorktreeSlash,
        SessionDir::InsideNestedRoot,
        SessionDir::Root,
    ];

    const WG41T_FOREIGN: [SessionDir; 2] =
        [SessionDir::OtherProjectSlash, SessionDir::InOuterProject];

    async fn wg41t_both(at_dir: SessionDir, local: bool) {
        let (logs, _guard) = capture_logs();
        let t = wg38t2_opencode(at_dir, &logs).await;
        let case = format!("opencode {at_dir:?}");
        if local {
            assert_local(&t, &logs, &case);
        } else {
            assert_foreign(&t, &logs, &case);
        }
        let (logs, _guard) = capture_logs();
        let t = wg38t2_pi(at_dir, &logs).await;
        let case = format!("pi {at_dir:?}");
        if local {
            assert_local(&t, &logs, &case);
        } else {
            assert_foreign(&t, &logs, &case);
        }
    }

    #[tokio::test]
    async fn wg41t_a_trailing_slash_or_a_root_nested_in_another_project_keeps_its_cost() {
        for at_dir in WG41T_LOCAL {
            wg41t_both(at_dir, true).await;
        }
    }

    #[tokio::test]
    async fn wg41t_a_trailing_slash_or_the_outer_project_of_a_nested_root_stores_null() {
        for at_dir in WG41T_FOREIGN {
            wg41t_both(at_dir, false).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg41t_a_removed_worktree_or_a_slashed_removed_dir_of_a_symlinked_root_keeps_its_cost()
    {
        for at_dir in WG41T_LOCAL_UNIX {
            wg41t_both(at_dir, true).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg41t_a_slashed_symlink_inside_the_root_into_another_project_stores_null() {
        wg41t_both(SessionDir::LinkOutSlash, false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg41t_a_relative_session_directory_that_resolves_into_the_root_stores_null() {
        wg41t_both(SessionDir::RelativeIntoRoot, false).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg41t_repro_a_worktree_named_after_a_symlink_out_of_the_root_stores_null() {
        for at_dir in [SessionDir::LinkOutWorktree, SessionDir::LinkOutWorktreeGone] {
            wg41t_both(at_dir, false).await;
        }
    }

    #[cfg(unix)]
    const WG42T_FOREIGN_UNIX: [SessionDir; 6] = [
        SessionDir::ChainOut,
        SessionDir::ChainOutGone,
        SessionDir::ChainOutWorktree,
        SessionDir::ChainOutWorktreeGone,
        SessionDir::ChainViaOutsideWorktree,
        SessionDir::ChainViaOutsideWorktreeGone,
    ];

    #[cfg(unix)]
    const WG42T_LOCAL_UNIX: [SessionDir; 6] = [
        SessionDir::ChainBackInWorktree,
        SessionDir::ChainBackInWorktreeGone,
        SessionDir::LinkInWorktree,
        SessionDir::LinkInWorktreeGone,
        SessionDir::LinkBackInWorktree,
        SessionDir::LinkBackInWorktreeGone,
    ];

    const WG42T_LOCAL: [SessionDir; 4] = [
        SessionDir::DoubleWorktree,
        SessionDir::DoubleWorktreeGone,
        SessionDir::WorktreeInWorktree,
        SessionDir::NestedInsideRoot,
    ];

    const WG42T_FOREIGN: [SessionDir; 3] = [
        SessionDir::DoubleWorktreeOfOther,
        SessionDir::DoubleWorktreeOtherFirst,
        SessionDir::WorktreeInOtherWorktree,
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg42t_a_chain_of_two_symlinks_out_of_the_root_stores_null_with_or_without_a_worktree_suffix(
    ) {
        for at_dir in WG42T_FOREIGN_UNIX {
            wg41t_both(at_dir, false).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg42t_a_worktree_fold_that_lands_on_a_symlink_back_into_the_root_keeps_its_cost() {
        for at_dir in WG42T_LOCAL_UNIX {
            wg41t_both(at_dir, true).await;
        }
    }

    #[tokio::test]
    async fn wg42t_a_worktree_name_nested_twice_of_the_project_keeps_its_cost() {
        for at_dir in WG42T_LOCAL {
            wg41t_both(at_dir, true).await;
        }
    }

    #[tokio::test]
    async fn wg42t_a_worktree_name_nested_twice_of_another_project_stores_null() {
        for at_dir in WG42T_FOREIGN {
            wg41t_both(at_dir, false).await;
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg44_a_dot_dot_replay_that_lands_on_a_symlink_into_another_project_stores_null() {
        for at_dir in [
            SessionDir::DotDotSiblingLink,
            SessionDir::DotDotSiblingLinkSub,
            SessionDir::DotDotLinkOutWorktree,
        ] {
            wg41t_both(at_dir, false).await;
        }
    }

    #[cfg(unix)]
    const WG44T_DOT_DOT: [(SessionDir, bool); 17] = [
        (SessionDir::DotDotSiblingLink, false),
        (SessionDir::DotDotSiblingLinkSub, false),
        (SessionDir::DdSiblingLinkGoneBelow, false),
        (SessionDir::DotDotLinkOutWorktree, false),
        (SessionDir::DdLinkOut, false),
        (SessionDir::DdLinkOutSub, false),
        (SessionDir::DdLinkOutBack, false),
        (SessionDir::DdLinkSubBack, false),
        (SessionDir::DdLinkSubUp, false),
        (SessionDir::DdChain, false),
        (SessionDir::DdChainWorktree, false),
        (SessionDir::DdDangling, false),
        (SessionDir::DdDanglingWorktree, false),
        (SessionDir::DdTwoUpLinkOutWorktree, false),
        (SessionDir::DdSub, true),
        (SessionDir::DdRealWorktreeSub, true),
        (SessionDir::DdLinkBack, true),
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg44t_a_dot_dot_after_a_missing_component_reads_by_where_it_physically_lands() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG44T_DOT_DOT).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    const WG45T_ACROSS_LINKS: [(SessionDir, bool); 13] = [
        (SessionDir::W45LinkOutBack, false),
        (SessionDir::W45LinkSubBack, false),
        (SessionDir::W45LinkSubUp, false),
        (SessionDir::W45LinkSubHome, true),
        (SessionDir::W45LinkBackUp, true),
        (SessionDir::W45ChainUp, false),
        (SessionDir::W45ChainBackUp, true),
        (SessionDir::W45DanglingUp, false),
        (SessionDir::W45LoopUp, false),
        (SessionDir::W45TwoUp, false),
        (SessionDir::W45DeepTwoUpHome, false),
        (SessionDir::W45SlashUp, false),
        (SessionDir::W45SiblingWtUp, false),
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg45t_a_dot_dot_across_an_existing_symlink_reads_where_the_kernel_places_it() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG45T_ACROSS_LINKS).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    const WG43T_FOREIGN_UNIX: [SessionDir; 6] = [
        SessionDir::SiblingWorktreeLink,
        SessionDir::SiblingWorktreeLinkSub,
        SessionDir::DanglingLink,
        SessionDir::DanglingLinkSub,
        SessionDir::LoopLink,
        SessionDir::LoopLinkSub,
    ];

    #[cfg(unix)]
    #[tokio::test]
    async fn wg43t_a_sibling_worktree_symlink_or_an_unfollowable_symlink_stores_null() {
        for at_dir in WG43T_FOREIGN_UNIX {
            wg41t_both(at_dir, false).await;
        }
    }

    #[tokio::test]
    async fn wg43t_a_root_named_with_a_worktree_suffix_keeps_its_cost() {
        let (logs, _guard) = capture_logs();
        let sessions = [
            ("ses_1", None, SessionDir::WtRoot),
            ("ses_x", None, SessionDir::WtRootSub),
        ];
        let groups = vec![
            vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
            vec![oc_run("ses_x", &[("ses_x", 0, Some(2.0))])],
        ];
        let t = oc_case_in(2.0, &sessions, groups, &logs).await;
        assert_local(&t, &logs, "opencode WtRoot");
        let (logs, _guard) = capture_logs();
        let runners = [
            ("pi", 1.0, SessionDir::WtRoot),
            ("pi", 2.0, SessionDir::WtRootSub),
        ];
        let t = budget_case_in(2.0, &runners, false, &logs).await;
        assert_local(&t, &logs, "pi WtRoot");
    }

    async fn wg43tp_misreads(first: SessionDir, cases: &[(SessionDir, bool)]) -> Vec<String> {
        let mut wrong = Vec::new();
        for &(at_dir, local) in cases {
            for runner in ["opencode", "pi"] {
                let (logs, _guard) = capture_logs();
                let t = if runner == "opencode" {
                    let sessions = [("ses_1", None, first), ("ses_x", None, at_dir)];
                    let groups = vec![
                        vec![oc_run("ses_1", &[("ses_1", 0, Some(1.0))])],
                        vec![oc_run("ses_x", &[("ses_x", 0, Some(2.0))])],
                    ];
                    oc_case_in(2.0, &sessions, groups, &logs).await
                } else {
                    let runners = [("pi", 1.0, first), ("pi", 2.0, at_dir)];
                    budget_case_in(2.0, &runners, false, &logs).await
                };
                let case = format!("{runner} {at_dir:?}");
                match (t.stored(&t.earlier[1]).is_some(), local) {
                    (true, true) => assert_local(&t, &logs, &case),
                    (false, false) => assert_foreign(&t, &logs, &case),
                    (known, _) => wrong.push(format!("{case}: known={known}, expected {local}")),
                }
            }
        }
        wrong
    }

    const WG43TP_EARLIER: [(SessionDir, bool); 22] = [
        (SessionDir::Root, true),
        (SessionDir::Subdir, true),
        (SessionDir::Worktree, true),
        (SessionDir::WorktreeSubdir, true),
        (SessionDir::RootSlash, true),
        (SessionDir::SubdirSlash, true),
        (SessionDir::WorktreeSlash, true),
        (SessionDir::InsideNestedRoot, true),
        (SessionDir::DoubleWorktree, true),
        (SessionDir::DoubleWorktreeGone, true),
        (SessionDir::WorktreeInWorktree, true),
        (SessionDir::NestedInsideRoot, true),
        (SessionDir::OtherProject, false),
        (SessionDir::Sibling, false),
        (SessionDir::Elsewhere, false),
        (SessionDir::OtherProjectSlash, false),
        (SessionDir::InOuterProject, false),
        (SessionDir::Relative, false),
        (SessionDir::Empty, false),
        (SessionDir::DoubleWorktreeOfOther, false),
        (SessionDir::DoubleWorktreeOtherFirst, false),
        (SessionDir::WorktreeInOtherWorktree, false),
    ];

    #[cfg(unix)]
    const WG43TP_EARLIER_UNIX: [(SessionDir, bool); 39] = [
        (SessionDir::Gone, true),
        (SessionDir::GoneWorktree, true),
        (SessionDir::LinkToRoot, true),
        (SessionDir::LinkedRootReal, true),
        (SessionDir::LinkedRootWorktree, true),
        (SessionDir::LinkedRootGone, true),
        (SessionDir::LinkedRootGoneWorktree, true),
        (SessionDir::DotDotInside, true),
        (SessionDir::LinkInDotDotGone, true),
        (SessionDir::LinkedRootGoneWorktreeBare, true),
        (SessionDir::LinkedRootGoneSlash, true),
        (SessionDir::ChainBackInWorktree, true),
        (SessionDir::ChainBackInWorktreeGone, true),
        (SessionDir::LinkInWorktree, true),
        (SessionDir::LinkInWorktreeGone, true),
        (SessionDir::LinkBackInWorktree, true),
        (SessionDir::LinkBackInWorktreeGone, true),
        (SessionDir::DotDotGone, false),
        (SessionDir::DotDotDeeper, false),
        (SessionDir::LinkedRootDotDot, false),
        (SessionDir::LinkOutDotDotGone, false),
        (SessionDir::LinkOutDotDotProject, false),
        (SessionDir::LinkOut, false),
        (SessionDir::LinkOutGone, false),
        (SessionDir::LinkOutSlash, false),
        (SessionDir::RelativeIntoRoot, false),
        (SessionDir::LinkOutWorktree, false),
        (SessionDir::LinkOutWorktreeGone, false),
        (SessionDir::ChainOut, false),
        (SessionDir::ChainOutGone, false),
        (SessionDir::ChainOutWorktree, false),
        (SessionDir::ChainOutWorktreeGone, false),
        (SessionDir::ChainViaOutsideWorktree, false),
        (SessionDir::ChainViaOutsideWorktreeGone, false),
        (SessionDir::SiblingWorktreeLink, false),
        (SessionDir::SiblingWorktreeLinkSub, false),
        (SessionDir::DanglingLink, false),
        (SessionDir::DanglingLinkSub, false),
        (SessionDir::LoopLink, false),
    ];

    #[cfg(unix)]
    const WG43TP_PHYSICAL_UNIX: [(SessionDir, bool); 11] = [
        (SessionDir::LoopLinkSub, false),
        (SessionDir::SiblingWorktreeLinkGone, false),
        (SessionDir::DanglingSiblingWorktree, false),
        (SessionDir::DanglingSiblingWorktreeSub, false),
        (SessionDir::DanglingInsideRoot, false),
        (SessionDir::DanglingInsideRootSub, false),
        (SessionDir::UnreadableLink, false),
        (SessionDir::LoopSiblingWorktree, false),
        (SessionDir::LinkOutWorktreeBare, false),
        (SessionDir::Gone, true),
        (SessionDir::GoneDeep, true),
    ];

    const WG43TP_WT_ROOT: [(SessionDir, bool); 7] = [
        (SessionDir::WtRoot, true),
        (SessionDir::WtRootSub, true),
        (SessionDir::WtRootGone, true),
        (SessionDir::WtRootFoldedInside, true),
        (SessionDir::WtRootDoubled, false),
        (SessionDir::WtRootOriginal, false),
        (SessionDir::WtRootPeer, false),
    ];

    #[tokio::test]
    async fn wg43tp_every_earlier_portable_known_case_reads_the_same_for_opencode_and_pi() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG43TP_EARLIER[..12]).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[tokio::test]
    async fn wg43tp_every_earlier_portable_unknown_case_reads_the_same_for_opencode_and_pi() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG43TP_EARLIER[12..]).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg43tp_every_earlier_symlink_known_case_reads_the_same_for_opencode_and_pi() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG43TP_EARLIER_UNIX[..17]).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg43tp_every_earlier_symlink_unknown_case_reads_the_same_for_opencode_and_pi() {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG43TP_EARLIER_UNIX[17..]).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg43tp_an_unfollowable_or_foreign_symlink_stores_null_and_a_removed_plain_dir_keeps_its_cost(
    ) {
        let wrong = wg43tp_misreads(SessionDir::Root, &WG43TP_PHYSICAL_UNIX).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[tokio::test]
    async fn wg43tp_a_root_named_with_a_worktree_suffix_reads_by_physical_location() {
        let wrong = wg43tp_misreads(SessionDir::WtRoot, &WG43TP_WT_ROOT).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn wg42t_every_earlier_table_case_reads_the_same_for_opencode_and_pi() {
        for at_dir in [
            SessionDir::LinkedRootWorktree,
            SessionDir::LinkedRootGone,
            SessionDir::DotDotGone,
            SessionDir::Gone,
            SessionDir::GoneWorktree,
            SessionDir::LinkToRoot,
            SessionDir::LinkedRootReal,
            SessionDir::Subdir,
            SessionDir::Worktree,
            SessionDir::WorktreeSubdir,
        ] {
            let local = !matches!(at_dir, SessionDir::DotDotGone);
            wg41t_both(at_dir, local).await;
        }
        for at_dir in WG38T2_FOREIGN {
            wg41t_both(at_dir, false).await;
        }
    }

    const CORR_P: &str = "corr-P";
    const P_TASK: &str = "build the parent goal";
    const F_TEXT: &str = "follow up on the parent goal";
    const MAIL_CHILD: &str = "WAGGLEDANCE_TEST_DELIVERY_MAIL_CHILD";

    struct Observed {
        r: Rig,
        home: tempfile::TempDir,
        set: JoinSet<()>,
        a: String,
        b: String,
    }

    fn db_of(home: &tempfile::TempDir) -> PathBuf {
        home.path().join("registry.db")
    }

    fn reopened(r: Rig, db: &std::path::Path) -> Rig {
        let mut config = Config::default();
        config.paseo.enabled = Some(true);
        let engine = Arc::new(Engine::new(SqliteStore::open(db).unwrap(), config));
        let mut delivery = Delivery::new(
            r.fake.clone(),
            engine.clone(),
            r._dir.path().join("data"),
            Arc::default(),
        )
        .with_homes(homes_in(r._dir.path()));
        delivery.backoff = [Duration::ZERO; 4];
        delivery.permission_poll = Duration::from_millis(1);
        delivery.mode_settle = Duration::from_millis(10);
        delivery.mode_poll = Duration::from_millis(1);
        delivery.paseo_retry = Duration::ZERO;
        Rig {
            fake: r.fake,
            engine,
            delivery,
            _dir: r._dir,
        }
    }

    fn family_run(r: &Rig, id: &str, text: &str, at: &str, label: Option<&str>, handoff: bool) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: label.map(str::to_string),
            task: text.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, None, None, Some("run-p"), handoff)
            .unwrap();
    }

    async fn observed() -> Observed {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.engine
            .set_hold(
                "agent-1",
                "waiting on the handed-off leader",
                Some(120),
                &now_rfc3339(),
            )
            .unwrap();
        let at = "2026-10-14T14:00:00Z";
        let p = Run {
            id: "run-p".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: P_TASK.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&p, None, Some(CORR_P), None)
            .unwrap();
        r.engine
            .set_run_expectation("run-p", &criteria(&["C1", "C2"]))
            .unwrap();
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(&r, "run-p", "held: waiting on the handed-off leader").await;
        let a = leader_of(&r, "run-p");
        family_run(&r, "run-c", "take over", "2026-10-14T14:00:05Z", None, true);
        r.engine
            .update_run_status("run-c", "working", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        r.engine
            .set_run_pane("run-c", &format!("{PASEO_PANE_PREFIX}agent-b"))
            .unwrap();
        r.fake.add_leader("agent-b", "idle", false);
        r.engine
            .finish_run(
                "run-c",
                "done",
                &now_rfc3339(),
                Some("handed off"),
                None,
                "test",
                None,
            )
            .unwrap();
        family_run(&r, "run-f", F_TEXT, "2026-10-14T14:00:06Z", None, false);
        for _ in 0..3 {
            let mut waits = JoinSet::new();
            r.delivery.tick(&mut waits).await;
            finish(&mut waits).await;
        }
        Observed {
            r,
            home,
            set,
            a,
            b: "agent-b".into(),
        }
    }

    const RESULT_BODY: &str =
        "Done: the parent goal\nProof: cargo test green\nLeft: nothing\nWhere: commit abc123\n";
    const MAIL_KIND: &str = "WAGGLEDANCE_TEST_DELIVERY_MAIL_KIND";

    fn mail_as(
        home: &tempfile::TempDir,
        corr: &str,
        kind: &str,
        body: &str,
    ) -> std::process::Output {
        std::fs::write(home.path().join("result.md"), body).unwrap();
        std::process::Command::new(std::env::current_exe().unwrap())
            .env("HOME", home.path())
            .env("WAGGLEDANCE_HOME", home.path())
            .env(MAIL_CHILD, corr)
            .env(MAIL_KIND, kind)
            .args([
                "--exact",
                "delivery::tests::result_mail_child",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
            ])
            .output()
            .unwrap()
    }

    fn mail_result(home: &tempfile::TempDir, corr: &str) {
        let out = mail_as(home, corr, "result", RESULT_BODY);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stdout}\n{stderr}");
        assert!(stdout.contains("1 passed"), "{stdout}\n{stderr}");
        assert!(stdout.contains("\"seq\""), "{stdout}\n{stderr}");
    }

    #[test]
    #[ignore]
    fn result_mail_child() {
        let Some(corr) = std::env::var_os(MAIL_CHILD) else {
            return;
        };
        let home = PathBuf::from(std::env::var_os("WAGGLEDANCE_HOME").unwrap());
        let kind = std::env::var(MAIL_KIND).unwrap_or_else(|_| "result".into());
        crate::mail::run(crate::cli::MailAction::Send {
            to: "wd".into(),
            corr: corr.into_string().unwrap(),
            kind,
            body_file: Some(home.join("result.md")),
        })
        .unwrap();
    }

    fn p_prompt() -> String {
        format!("{P_TASK}\n\n[waggledance] criteria to report on: C1, C2")
    }

    fn sends_to(r: &Rig, leader: &str) -> usize {
        r.fake
            .calls()
            .iter()
            .filter(|c| match c {
                Call::SendAndWait(id, _) | Call::Send(id, _) => id == leader,
                _ => false,
            })
            .count()
    }

    fn f_sends(r: &Rig) -> Vec<String> {
        send_waits(r)
            .into_iter()
            .filter(|(_, text)| text == F_TEXT)
            .map(|(id, _)| id)
            .collect()
    }

    async fn ticks(r: &Rig, n: usize) {
        for _ in 0..n {
            r.tick().await;
        }
    }

    #[tokio::test]
    async fn observed_handoff_case_before_the_result_mail_keeps_the_follow_up_queued_behind_the_held_parent(
    ) {
        let o = observed().await;
        let r = &o.r;
        assert_eq!(o.a, "agent-1");
        assert_eq!(r.engine.run_caller("run-p").unwrap(), None);
        assert!(r.engine.get_task(CORR_P).unwrap().is_none());
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_some());
        assert_eq!(r.status("run-p"), "working");
        assert_eq!(r.status("run-c"), "done");
        assert_eq!(r.status("run-f"), "queued");
        assert!(f_sends(r).is_empty());
        assert_eq!(r.started_tasks().len(), 1);
        assert_eq!(r.engine.run_attempts("run-f").unwrap(), Some(0));
        let header = r
            .delivery
            .state
            .lock()
            .unwrap()
            .headers
            .get("run-f")
            .cloned()
            .unwrap_or_default();
        assert!(!header.contains("[waggledance] queued:"), "{header}");
        assert!(!r.delivery.state.lock().unwrap().held.contains_key("run-f"));
    }

    #[tokio::test]
    async fn observed_handoff_case_a_result_mail_frees_the_parent_and_the_follow_up_reaches_the_successor_once(
    ) {
        let mut o = observed().await;
        mail_result(&o.home, CORR_P);
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut o.set).await;
        let r = &o.r;
        assert_ne!(r.status("run-p"), "working");
        assert_eq!(r.status("run-p"), "done");
        ticks(r, 4).await;
        assert_eq!(f_sends(r), vec![o.b.clone()]);
        assert_eq!(r.status("run-f"), "done");
        assert_eq!(leader_of(r, "run-f"), o.b);
        assert_eq!(sends_to(r, &o.a), 0);
        assert_eq!(r.started_tasks(), vec![p_prompt()]);
        let (kind, _) = r.engine.run_continuation("run-f").unwrap().unwrap();
        assert_eq!(kind, "resume");
    }

    #[tokio::test]
    async fn observed_handoff_case_across_two_delivery_restarts_sends_the_follow_up_exactly_once() {
        let mut o = observed().await;
        o.set.shutdown().await;
        let db = db_of(&o.home);
        let r = reopened(o.r, &db);
        assert_eq!(r.status("run-p"), "working");
        assert_eq!(r.status("run-f"), "queued");
        r.engine
            .set_hold(&o.b, "busy with its own child", Some(120), &now_rfc3339())
            .unwrap();
        mail_result(&o.home, CORR_P);
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_none());
        assert!(r.engine.live_hold(&o.b, &now_rfc3339()).unwrap().is_some());
        let mut set = JoinSet::new();
        for _ in 0..400 {
            r.delivery.tick(&mut set).await;
            if !f_sends(&r).is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        until_header(&r, "run-f", "held: busy with its own child").await;
        assert_eq!(r.status("run-p"), "done");
        assert_eq!(r.status("run-f"), "working");
        assert_eq!(f_sends(&r), vec![o.b.clone()]);
        set.shutdown().await;

        let r = reopened(r, &db);
        assert_eq!(r.status("run-f"), "working");
        r.engine.release_hold(&o.b).unwrap();
        ticks(&r, 4).await;
        assert_eq!(r.status("run-f"), "done");
        assert_eq!(f_sends(&r), vec![o.b.clone()]);
        assert!(r.fake.calls().contains(&Call::Wait(o.b.clone())));
        assert_eq!(sends_to(&r, &o.a), 0);
        assert_eq!(r.started_tasks(), vec![p_prompt()]);
    }

    #[tokio::test]
    async fn observed_handoff_case_with_the_successor_archived_opens_a_leader_carrying_the_parents_criteria(
    ) {
        let mut o = observed().await;
        o.r.fake.archive(&o.b).await.unwrap();
        mail_result(&o.home, CORR_P);
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut o.set).await;
        let r = &o.r;
        ticks(r, 4).await;
        assert_eq!(r.status("run-f"), "done");
        let fresh = leader_of(r, "run-f");
        assert_ne!(fresh, o.a);
        assert_ne!(fresh, o.b);
        assert!(f_sends(r).is_empty());
        assert_eq!(sends_to(r, &o.a) + sends_to(r, &o.b), 0);
        let started = r.started_tasks();
        assert_eq!(started.len(), 2, "{started:?}");
        let prompt = &started[1];
        assert!(!prompt.contains(P_TASK), "{prompt}");
        assert!(prompt.starts_with(F_TEXT), "{prompt}");
        assert!(
            prompt.contains("[waggledance] criteria to report on: C1, C2"),
            "{prompt}"
        );
        assert_eq!(
            r.engine.run_expectation("run-f").unwrap().criteria,
            criteria(&["C1", "C2"]).criteria
        );
        let (kind, _) = r.engine.run_continuation("run-f").unwrap().unwrap();
        assert_eq!(kind, "recover");
    }

    #[tokio::test]
    async fn observed_handoff_case_a_reviewer_follow_up_never_reuses_the_parent_or_the_successor() {
        let mut o = observed().await;
        mail_result(&o.home, CORR_P);
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut o.set).await;
        let r = &o.r;
        ticks(r, 3).await;
        assert_eq!(f_sends(r), vec![o.b.clone()]);
        r.fake.set_status(&o.a, "idle");
        r.fake.set_status(&o.b, "idle");
        family_run(
            r,
            "run-rv",
            "review the parent goal",
            "2026-10-14T14:00:09Z",
            Some("reviewer"),
            false,
        );
        ticks(r, 3).await;
        assert_eq!(r.status("run-rv"), "done");
        let reviewer = leader_of(r, "run-rv");
        assert_ne!(reviewer, o.a);
        assert_ne!(reviewer, o.b);
        assert!(send_waits(r)
            .iter()
            .all(|(_, text)| text != "review the parent goal"));
        let (kind, _) = r.engine.run_continuation("run-rv").unwrap().unwrap();
        assert_eq!(kind, "fresh");
        let prompt = r.started_tasks().last().unwrap().clone();
        assert!(prompt.contains("C1, C2"), "{prompt}");
    }

    #[tokio::test]
    async fn observed_handoff_case_a_pre_send_failure_on_the_follow_up_stops_at_the_requeue_cap() {
        let mut o = observed().await;
        o.r.fake.archive(&o.b).await.unwrap();
        o.r.fake.state.lock().unwrap().workspaces_fail = true;
        mail_result(&o.home, CORR_P);
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut o.set).await;
        let r = &o.r;
        assert_eq!(r.status("run-p"), "done");
        for attempt in 1..=MAX_RUN_ATTEMPTS {
            r.tick().await;
            assert_eq!(r.status("run-f"), "queued");
            assert_eq!(r.engine.run_attempts("run-f").unwrap(), Some(attempt));
        }
        r.tick().await;
        assert_eq!(r.status("run-f"), "lost");
        assert_eq!(
            r.engine.run_attempts("run-f").unwrap(),
            Some(MAX_RUN_ATTEMPTS)
        );
        assert!(r.engine.run_attempts("run-f").unwrap().unwrap() <= 3);
        let last = r.engine.run_transitions("run-f").unwrap().pop().unwrap();
        assert_eq!(last.reason.as_deref(), Some("requeue cap reached"));
        r.fake.state.lock().unwrap().workspaces_fail = false;
        ticks(r, 2).await;
        assert_eq!(r.status("run-f"), "lost");
        assert!(f_sends(r).is_empty());
        assert_eq!(r.started_tasks(), vec![p_prompt()]);
    }

    fn corr_follow(r: &Rig, id: &str, of: &str, corr: &str, text: &str, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: text.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&run, Some(corr), None, Some(of), false)
            .unwrap();
    }

    fn open_on(r: &Rig, id: &str, corr: &str, pane: &str, status: &str, at: &str) {
        let run = Run {
            id: id.into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: format!("work of {corr}"),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&run, None, Some(corr), None)
            .unwrap();
        r.engine
            .update_run_status(id, status, &now_rfc3339(), None, None, "test", None)
            .unwrap();
        r.engine.set_run_pane(id, pane).unwrap();
    }

    fn parent_criteria_kept(r: &Rig) {
        assert_eq!(
            r.engine.run_expectation("run-p").unwrap().criteria,
            criteria(&["C1", "C2"]).criteria
        );
    }

    async fn stays(r: &Rig, id: &str, status: &str) {
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(2)).await;
            assert_eq!(r.status(id), status, "{id}");
        }
    }

    #[tokio::test]
    async fn probe_a_late_duplicate_result_mail_for_the_parent_keeps_the_successors_own_hold() {
        let mut o = observed().await;
        mail_result(&o.home, CORR_P);
        finish(&mut o.set).await;
        let r = &o.r;
        ticks(r, 4).await;
        assert_eq!(f_sends(r), vec![o.b.clone()]);
        assert_eq!(r.status("run-f"), "done");
        r.fake.set_status(&o.b, "idle");
        r.engine
            .set_hold(&o.b, "on its own child", Some(120), &now_rfc3339())
            .unwrap();
        corr_follow(
            r,
            "run-q",
            "run-f",
            "corr-Q",
            "own work of the successor",
            "2026-10-14T14:00:20Z",
        );
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        until_header(r, "run-q", "held: on its own child").await;
        assert_eq!(r.status("run-q"), "working");
        assert_eq!(leader_of(r, "run-q"), o.b);

        mail_result(&o.home, CORR_P);
        assert!(r.engine.live_hold(&o.b, &now_rfc3339()).unwrap().is_some());
        stays(r, "run-q", "working").await;
        ticks(r, 3).await;
        assert_eq!(r.status("run-q"), "working");
        assert_eq!(r.status("run-p"), "done");
        assert_eq!(f_sends(r), vec![o.b.clone()]);
        assert_eq!(sends_to(r, &o.a), 0);
        parent_criteria_kept(r);

        mail_result(&o.home, "corr-Q");
        assert!(r.engine.live_hold(&o.b, &now_rfc3339()).unwrap().is_none());
        finish(&mut set).await;
        assert_eq!(r.status("run-q"), "done");
        assert_eq!(f_sends(r), vec![o.b.clone()]);
        assert_eq!(r.started_tasks(), vec![p_prompt()]);
    }

    #[tokio::test]
    async fn probe_two_corrs_on_one_leader_a_follow_up_corr_waits_queued_and_its_mail_keeps_the_hold(
    ) {
        let mut o = observed().await;
        let r = &o.r;
        corr_follow(
            r,
            "run-y",
            "run-p",
            "corr-Y",
            "second corr on the parent leader",
            "2026-10-14T14:00:07Z",
        );
        ticks(r, 3).await;
        assert_eq!(r.status("run-y"), "queued");
        mail_result(&o.home, "corr-Y");
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_some());
        stays(r, "run-p", "working").await;
        assert_eq!(r.status("run-y"), "queued");
        assert_eq!(r.status("run-f"), "queued");

        mail_result(&o.home, CORR_P);
        finish(&mut o.set).await;
        let r = &o.r;
        assert_eq!(r.status("run-p"), "done");
        ticks(r, 4).await;
        let sends = send_waits(r);
        let y = sends
            .iter()
            .filter(|(_, t)| t == "second corr on the parent leader")
            .count();
        assert!(y <= 1, "{sends:?}");
        assert_eq!(f_sends(r).len(), 1, "{sends:?}");
        assert_ne!(r.status("run-y"), "queued");
        parent_criteria_kept(r);
    }

    #[tokio::test]
    async fn probe_a_result_mail_frees_a_blocked_runs_leader_but_keeps_it_blocked_with_its_question(
    ) {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.add_leader("lead-bl", "idle", false);
        open_on(
            &r,
            "run-bl",
            "corr-BL",
            "paseo:lead-bl",
            "blocked",
            "2026-10-14T14:00:00Z",
        );
        r.engine
            .set_run_expectation("run-bl", &criteria(&["C1"]))
            .unwrap();
        r.engine
            .set_hold("lead-bl", "waiting", Some(120), &now_rfc3339())
            .unwrap();
        r.engine
            .insert_inbox_message("wd", "corr-BL", "proj-1", "question", "which db?", NOW)
            .unwrap();
        mail_result(&home, "corr-BL");
        assert!(r
            .engine
            .live_hold("lead-bl", &now_rfc3339())
            .unwrap()
            .is_none());
        let mut set = JoinSet::new();
        for _ in 0..3 {
            r.delivery.tick(&mut set).await;
        }
        stays(&r, "run-bl", "blocked").await;
        assert_eq!(set.len(), 1);
        assert_eq!(sends_to(&r, "lead-bl"), 0);
        assert!(r.fake.calls().contains(&Call::Wait("lead-bl".into())));
        let open: Vec<String> = r
            .engine
            .unanswered_questions()
            .unwrap()
            .into_iter()
            .map(|q| q.corr)
            .collect();
        assert_eq!(open, vec!["corr-BL".to_string()]);
        assert!(r.started_tasks().is_empty());
        assert_eq!(
            r.engine.run_expectation("run-bl").unwrap().criteria,
            criteria(&["C1"]).criteria
        );
        set.shutdown().await;
    }

    #[tokio::test]
    async fn probe_an_invalid_mail_releases_nothing_and_criteria_reach_the_fresh_follow_up() {
        let mut o = observed().await;
        o.r.fake.archive(&o.b).await.unwrap();
        let refused = [
            ("bogus", RESULT_BODY, "is not one a leader may send"),
            ("result", "   \n", "the body is empty"),
            ("result", "Done: x\n", "missing the done-report parts"),
        ];
        for (kind, body, why) in refused {
            let out = mail_as(&o.home, CORR_P, kind, body);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{kind}: {stderr}");
            assert!(stderr.contains(why), "{kind}: {stderr}");
        }
        let unknown = mail_as(&o.home, "corr-none", "result", RESULT_BODY);
        assert_eq!(unknown.status.code(), Some(2));
        let progress = mail_as(&o.home, CORR_P, "progress", "half way");
        assert!(progress.status.success());
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_some());
        stays(&o.r, "run-p", "working").await;
        ticks(&o.r, 2).await;
        assert_eq!(o.r.status("run-p"), "working");
        assert_eq!(o.r.status("run-f"), "queued");
        parent_criteria_kept(&o.r);

        mail_result(&o.home, CORR_P);
        finish(&mut o.set).await;
        let r = &o.r;
        ticks(r, 4).await;
        assert_eq!(r.status("run-f"), "done");
        let started = r.started_tasks();
        assert_eq!(started.len(), 2, "{started:?}");
        assert!(
            started[1].contains("[waggledance] criteria to report on: C1, C2"),
            "{}",
            started[1]
        );
        assert_eq!(
            r.engine.run_expectation("run-f").unwrap().criteria,
            criteria(&["C1", "C2"]).criteria
        );
        parent_criteria_kept(r);
    }

    #[tokio::test]
    async fn probe_a_result_mail_during_the_first_turn_releases_nothing_and_the_later_hold_still_waits(
    ) {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(1500);
        r.engine
            .set_hold("agent-1", "waiting on the child", Some(120), &now_rfc3339())
            .unwrap();
        let at = "2026-10-14T14:00:00Z";
        let n = Run {
            id: "run-n".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "first turn work".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&n, None, Some("corr-N"), None)
            .unwrap();
        r.engine
            .set_run_expectation("run-n", &criteria(&["C9"]))
            .unwrap();
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        for _ in 0..500 {
            if r.status("run-n") == "working" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(r.status("run-n"), "working");
        assert_eq!(
            r.engine.get_run("run-n").unwrap().unwrap().pane_id,
            "paseo:pending"
        );
        mail_result(&home, "corr-N");
        assert_eq!(
            r.engine.get_run("run-n").unwrap().unwrap().pane_id,
            "paseo:pending"
        );
        assert!(r
            .engine
            .live_hold("agent-1", &now_rfc3339())
            .unwrap()
            .is_some());

        until_header(&r, "run-n", "held: waiting on the child").await;
        assert_eq!(leader_of(&r, "run-n"), "agent-1");
        stays(&r, "run-n", "working").await;
        mail_result(&home, "corr-N");
        assert!(r
            .engine
            .live_hold("agent-1", &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut set).await;
        assert_eq!(r.status("run-n"), "done");
        assert_eq!(
            r.started_tasks(),
            vec!["first turn work\n\n[waggledance] criteria to report on: C9".to_string()]
        );
    }

    fn family_shape(r: &Rig, p_pane: Option<&str>, h_caller: Option<&str>) {
        root_workspace(r);
        pending_run(r, "run-g", None, "caller-1", false, "2026-10-14T14:00:00Z");
        r.engine
            .set_run_pane("run-g", &format!("{PASEO_PANE_PREFIX}lead-g"))
            .unwrap();
        r.fake.add_leader("lead-g", "idle", false);
        r.engine
            .finish_run(
                "run-g",
                "done",
                &now_rfc3339(),
                Some("ok"),
                None,
                "test",
                None,
            )
            .unwrap();
        pending_run(
            r,
            "run-p",
            Some("run-g"),
            "lead-g",
            false,
            "2026-10-14T14:00:01Z",
        );
        r.engine
            .update_run_status("run-p", "working", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        if let Some(pane) = p_pane {
            r.engine
                .set_run_pane("run-p", &format!("{PASEO_PANE_PREFIX}{pane}"))
                .unwrap();
            r.fake.add_leader(pane, "running", false);
        }
        let at = "2026-10-14T14:00:02Z";
        let h = Run {
            id: "run-h".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "carry on".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_follow_up_run(&h, None, h_caller, Some("run-p"), true)
            .unwrap();
    }

    #[tokio::test]
    async fn probe_the_handoff_note_names_the_started_parents_own_leader_over_its_caller() {
        let r = rig();
        family_shape(&r, Some("lead-p"), Some("lead-x"));
        r.tick().await;
        let header = r.transcript("run-h");
        assert!(
            header.contains("handoff of run run-p: takes over from leader lead-p"),
            "{header}"
        );
        assert!(!header.contains("lead-g"), "{header}");
        assert!(!header.contains("lead-x"), "{header}");
    }

    #[tokio::test]
    async fn probe_the_handoff_note_of_a_pending_parent_with_no_paseo_caller_names_no_family_leader(
    ) {
        for caller in [None, Some(paseo::WD_CALLER)] {
            let r = rig();
            family_shape(&r, None, caller);
            r.tick().await;
            let header = r.transcript("run-h");
            assert!(
                header.contains(
                    "handoff of run run-p: takes over from run run-p (its leader is not recorded yet)"
                ),
                "{caller:?}: {header}"
            );
            assert!(!header.contains("lead-g"), "{caller:?}: {header}");
        }
    }

    fn shared_pane_with_y(o: &Observed) {
        open_on(
            &o.r,
            "run-y",
            "corr-Y",
            &format!("{PASEO_PANE_PREFIX}{}", o.a),
            "working",
            "2026-10-14T14:00:07Z",
        );
    }

    #[tokio::test]
    async fn a_result_mail_for_one_corr_keeps_another_corrs_wait_on_a_shared_leader() {
        let mut o = observed().await;
        shared_pane_with_y(&o);
        assert_eq!(o.r.status("run-p"), "working");
        mail_result(&o.home, "corr-Y");
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_some());
        ticks(&o.r, 4).await;
        assert_eq!(o.r.status("run-p"), "working");
        mail_result(&o.home, CORR_P);
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
        finish(&mut o.set).await;
        assert_eq!(o.r.status("run-p"), "done");
    }

    async fn corr_z_on_the_shared_pane(status: &str) -> Observed {
        let mut o = observed().await;
        shared_pane_with_y(&o);
        o.r.engine
            .update_run_status("run-p", "done", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        o.r.engine.set_run_pane("run-p", "paseo:pending").unwrap();
        open_on(
            &o.r,
            "run-z",
            "corr-Z",
            &format!("{PASEO_PANE_PREFIX}{}", o.a),
            status,
            "2026-10-14T14:00:08Z",
        );
        o.set.shutdown().await;
        o
    }

    #[tokio::test]
    async fn a_requeued_run_of_another_corr_does_not_keep_the_leaders_hold_after_a_result_mail() {
        let o = corr_z_on_the_shared_pane("queued").await;
        mail_result(&o.home, "corr-Y");
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn a_working_or_blocked_run_of_another_corr_keeps_the_leaders_hold_after_a_result_mail() {
        for status in ["working", "blocked"] {
            let o = corr_z_on_the_shared_pane(status).await;
            mail_result(&o.home, "corr-Y");
            assert!(
                o.r.engine
                    .live_hold(&o.a, &now_rfc3339())
                    .unwrap()
                    .is_some(),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn after_a_restart_a_mail_for_one_corr_keeps_the_hold_until_the_other_corr_reports() {
        let mut o = observed().await;
        shared_pane_with_y(&o);
        o.set.shutdown().await;
        let db = db_of(&o.home);
        let r = reopened(o.r, &db);
        assert!(!r.delivery.state.lock().unwrap().recovered);
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        mail_result(&o.home, "corr-Y");
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_some());
        for _ in 0..20 {
            r.delivery.tick(&mut set).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(r.status("run-p"), "working");
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_some());
        mail_result(&o.home, CORR_P);
        assert!(r.engine.live_hold(&o.a, &now_rfc3339()).unwrap().is_none());
        finish(&mut set).await;
        assert_eq!(r.status("run-p"), "done");
    }

    #[tokio::test]
    async fn a_result_mail_keeps_the_hold_when_its_task_leader_is_the_one_another_corr_waits_on() {
        let mut o = observed().await;
        shared_pane_with_y(&o);
        o.r.engine
            .insert_task("corr-Y", "proj-1", &now_rfc3339())
            .unwrap();
        o.r.engine
            .mark_task_delivered("corr-Y", &o.a, &now_rfc3339())
            .unwrap();
        o.r.engine
            .update_run_status("run-y", "done", &now_rfc3339(), None, None, "test", None)
            .unwrap();
        o.r.engine.set_run_pane("run-y", "paseo:pending").unwrap();
        mail_result(&o.home, "corr-Y");
        assert!(o
            .r
            .engine
            .live_hold(&o.a, &now_rfc3339())
            .unwrap()
            .is_some());
        assert_eq!(o.r.status("run-p"), "working");
        o.set.shutdown().await;
    }

    const ASK_CORR: &str = "corr-ask";

    struct Asking {
        r: Rig,
        home: tempfile::TempDir,
        set: JoinSet<()>,
        leader: String,
    }

    async fn blocked_on_a_permission() -> Asking {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.state.lock().unwrap().run_after = Duration::from_millis(100);
        r.fake.push_turn_end(TurnEnd::Permission);
        r.fake.push_turn_end(TurnEnd::Other {
            status: "idle".into(),
            message: "Agent is idle.".into(),
        });
        r.engine
            .insert_task(ASK_CORR, "proj-1", &now_rfc3339())
            .unwrap();
        let at = "2026-10-14T14:00:00Z";
        let run = Run {
            id: "run-ask".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: format!("Task waggledance#{ASK_CORR} from wd.\n\nchoose the database"),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&run, None, Some(ASK_CORR), None)
            .unwrap();
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        for _ in 0..500 {
            if r.fake.state.lock().unwrap().agents.contains_key("agent-1") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        r.fake.set_permissions("agent-1", &["Write"]);
        for _ in 0..500 {
            if r.status("run-ask") == "blocked" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        stays(&r, "run-ask", "blocked").await;
        let leader = leader_of(&r, "run-ask");
        assert_eq!(leader, "agent-1");
        Asking {
            r,
            home,
            set,
            leader,
        }
    }

    fn ask(a: &Asking) {
        let out = mail_as(&a.home, ASK_CORR, "question", "which database?");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        queue_after(&a.r, "run-next", &["run-ask"]);
    }

    fn open_question_corrs(r: &Rig) -> Vec<String> {
        r.engine
            .unanswered_questions()
            .unwrap()
            .into_iter()
            .map(|q| q.corr)
            .collect()
    }

    async fn a_result_mail_decides_nothing(a: &mut Asking, allowed: &[&str]) {
        let sends = sends_to(&a.r, &a.leader);
        let started = a.r.started_tasks();
        mail_result(&a.home, ASK_CORR);
        for _ in 0..5 {
            a.r.delivery.tick(&mut a.set).await;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let r = &a.r;
        let status = r.status("run-ask");
        assert!(allowed.contains(&status.as_str()), "run-ask is {status}");
        assert_eq!(open_question_corrs(r), vec![ASK_CORR.to_string()]);
        assert_eq!(r.engine.run_acceptance("run-ask").unwrap(), None);
        assert_ne!(
            r.engine.get_task(ASK_CORR).unwrap().unwrap().state,
            "closed"
        );
        assert!(r.engine.latest_run_result("run-ask").unwrap().is_none());
        let gate = dependency_gate(&r.engine.run_dependencies("run-next").unwrap());
        assert_ne!(gate, DependencyGate::Ready);
        let next = r.status("run-next");
        assert!(matches!(next.as_str(), "queued" | "blocked"), "{next}");
        assert_eq!(sends_to(r, &a.leader), sends);
        assert_eq!(r.started_tasks(), started);
    }

    #[tokio::test]
    async fn a_result_mail_on_a_blocked_run_with_an_open_question_stands_in_for_no_human_decision()
    {
        let mut a = blocked_on_a_permission().await;
        ask(&a);
        a_result_mail_decides_nothing(&mut a, &["blocked", "done"]).await;
        a.set.shutdown().await;
    }

    #[tokio::test]
    async fn a_result_mail_on_a_done_run_with_an_open_question_stands_in_for_no_human_decision() {
        let mut a = blocked_on_a_permission().await;
        a.r.set_logs(&a.leader, "[User] choose the database\nasking first\n");
        a.r.fake.set_permissions(&a.leader, &[]);
        finish(&mut a.set).await;
        assert_eq!(a.r.status("run-ask"), "done");
        ask(&a);
        a_result_mail_decides_nothing(&mut a, &["done"]).await;
        a.set.shutdown().await;
    }

    #[tokio::test]
    async fn a_dependent_of_a_done_run_with_no_verdict_starts_once() {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        let at = "2026-10-14T14:00:00Z";
        let run = Run {
            id: "run-dep".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: "first".into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&run, None, Some("corr-dep"), None)
            .unwrap();
        r.tick().await;
        assert_eq!(r.status("run-dep"), "done");
        queue_after(&r, "run-next", &["run-dep"]);
        mail_result(&home, "corr-dep");
        ticks(&r, 5).await;
        assert_eq!(r.status("run-next"), "done");
        assert!(r.engine.latest_run_result("run-dep").unwrap().is_none());
        assert_eq!(
            dependency_gate(&r.engine.run_dependencies("run-next").unwrap()),
            DependencyGate::Ready
        );
        assert_eq!(r.started_tasks().len(), 2);
    }

    #[test]
    fn an_answered_question_holds_the_dependent_until_the_reply_run_is_done() {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        let insert = |id: &str, request: &str, at: &str| {
            let run = Run {
                id: id.into(),
                project_id: "proj-1".into(),
                pane_id: "paseo:pending".into(),
                preset_label: None,
                task: id.into(),
                baseline: at.into(),
                marker: String::new(),
                status: "queued".into(),
                created_at: at.into(),
                updated_at: at.into(),
            };
            r.engine
                .insert_run_with_request(&run, None, Some(request), None)
                .unwrap();
        };
        let gate = || dependency_gate(&r.engine.run_dependencies("run-next").unwrap());
        insert("run-ask", ASK_CORR, "2026-10-14T14:00:00Z");
        end_run(&r, "run-ask", "done");
        queue_after(&r, "run-next", &["run-ask"]);
        assert_eq!(gate(), DependencyGate::Ready);

        let out = mail_as(&home, ASK_CORR, "question", "which database?");
        assert!(out.status.success());
        assert_eq!(gate(), DependencyGate::Waiting);

        insert(
            "run-reply",
            &format!("{ASK_CORR}:1"),
            "2026-10-14T15:00:00Z",
        );
        r.engine
            .answer_questions(ASK_CORR, "2026-10-14T15:00:00Z")
            .unwrap();
        assert_eq!(gate(), DependencyGate::Waiting);

        end_run(&r, "run-reply", "done");
        assert_eq!(gate(), DependencyGate::Ready);
    }

    const LEAD_A: &str = "lead-a";

    fn queue_p(r: &Rig, at: &str) {
        let p = Run {
            id: "run-p".into(),
            project_id: "proj-1".into(),
            pane_id: "paseo:pending".into(),
            preset_label: None,
            task: P_TASK.into(),
            baseline: at.into(),
            marker: String::new(),
            status: "queued".into(),
            created_at: at.into(),
            updated_at: at.into(),
        };
        r.engine
            .insert_run_with_request(&p, None, Some(CORR_P), None)
            .unwrap();
        r.engine
            .set_run_expectation("run-p", &criteria(&["C1", "C2"]))
            .unwrap();
    }

    fn held(r: &Rig, leader: &str) -> bool {
        r.engine
            .live_hold(leader, &now_rfc3339())
            .unwrap()
            .is_some()
    }

    async fn requeued_behind_a_held_leader(p_on_a: bool) -> (Rig, tempfile::TempDir) {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.add_leader(LEAD_A, "running", false);
        r.engine
            .set_hold(LEAD_A, "waiting on corr-Y", Some(120), &now_rfc3339())
            .unwrap();
        queue_p(&r, "2026-10-14T14:00:00Z");
        r.fake.state.lock().unwrap().no_providers = true;
        r.tick().await;
        assert_eq!(r.status("run-p"), "queued");
        assert_eq!(r.engine.run_attempts("run-p").unwrap(), Some(1));
        assert_eq!(
            r.engine.get_run("run-p").unwrap().unwrap().pane_id,
            "paseo:pending"
        );
        assert!(r.started_tasks().is_empty());
        if p_on_a {
            r.engine
                .set_run_pane("run-p", &format!("{PASEO_PANE_PREFIX}{LEAD_A}"))
                .unwrap();
        }
        open_on(
            &r,
            "run-y",
            "corr-Y",
            &format!("{PASEO_PANE_PREFIX}{LEAD_A}"),
            "working",
            "2026-10-14T14:00:07Z",
        );
        (r, home)
    }

    async fn resent_once_and_done(r: &Rig) {
        r.fake.state.lock().unwrap().no_providers = false;
        ticks(r, 3).await;
        assert_eq!(r.status("run-p"), "done");
        assert_eq!(r.started_tasks(), vec![p_prompt()]);
        assert_ne!(leader_of(r, "run-p"), LEAD_A);
        assert_eq!(
            r.engine.run_expectation("run-p").unwrap().criteria,
            criteria(&["C1", "C2"]).criteria
        );
    }

    #[tokio::test]
    async fn probe_a_requeued_run_is_resent_once_with_its_criteria_after_another_corrs_mail_frees_its_leader(
    ) {
        for p_on_a in [false, true] {
            let (r, home) = requeued_behind_a_held_leader(p_on_a).await;
            assert!(held(&r, LEAD_A));
            mail_result(&home, "corr-Y");
            assert!(!held(&r, LEAD_A), "p_on_a={p_on_a}");
            resent_once_and_done(&r).await;
        }
    }

    #[tokio::test]
    async fn probe_delivery_resends_a_requeued_run_while_its_former_leader_is_still_held() {
        for p_on_a in [false, true] {
            let (r, _home) = requeued_behind_a_held_leader(p_on_a).await;
            resent_once_and_done(&r).await;
            assert!(held(&r, LEAD_A), "p_on_a={p_on_a}");
        }
    }

    #[tokio::test]
    async fn probe_a_restart_between_the_requeue_and_the_mail_resends_the_run_once_with_its_criteria(
    ) {
        for p_on_a in [false, true] {
            let (r, home) = requeued_behind_a_held_leader(p_on_a).await;
            let r = reopened(r, &db_of(&home));
            assert!(!r.delivery.state.lock().unwrap().recovered);
            r.fake.state.lock().unwrap().no_providers = true;
            let mut set = JoinSet::new();
            r.delivery.tick(&mut set).await;
            assert!(r.delivery.state.lock().unwrap().recovered);
            assert_eq!(r.status("run-p"), "queued");
            assert_eq!(r.status("run-y"), "working");
            assert!(held(&r, LEAD_A));
            mail_result(&home, "corr-Y");
            assert!(!held(&r, LEAD_A), "p_on_a={p_on_a}");
            finish(&mut set).await;
            assert_eq!(r.status("run-y"), "done");
            resent_once_and_done(&r).await;
        }
    }

    async fn live_on_a_held_leader(
        blocked: bool,
        created_at: &str,
    ) -> (Rig, tempfile::TempDir, JoinSet<()>) {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.engine
            .set_hold("agent-1", "waiting on the child", Some(120), &now_rfc3339())
            .unwrap();
        queue_p(&r, created_at);
        if blocked {
            r.fake.state.lock().unwrap().run_after = Duration::from_millis(300);
            r.fake.push_turn_end(TurnEnd::Permission);
        }
        let mut set = JoinSet::new();
        r.delivery.tick(&mut set).await;
        if blocked {
            for _ in 0..2000 {
                if r.fake.state.lock().unwrap().agents.contains_key("agent-1") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            r.fake.set_permissions("agent-1", &["Bash"]);
            for _ in 0..2000 {
                if r.status("run-p") == "blocked" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            assert_eq!(r.status("run-p"), "blocked");
        } else {
            until_header(&r, "run-p", "held: waiting on the child").await;
            assert_eq!(r.status("run-p"), "working");
        }
        assert_eq!(leader_of(&r, "run-p"), "agent-1");
        open_on(
            &r,
            "run-y",
            "corr-Y",
            &format!("{PASEO_PANE_PREFIX}agent-1"),
            "working",
            "2026-10-14T14:00:07Z",
        );
        (r, home, set)
    }

    #[tokio::test]
    async fn probe_a_working_or_blocked_run_keeps_its_leaders_hold_until_its_own_result_mail() {
        for blocked in [false, true] {
            let live = if blocked { "blocked" } else { "working" };
            let (r, home, mut set) = live_on_a_held_leader(blocked, "2026-10-14T14:00:00Z").await;
            mail_result(&home, "corr-Y");
            assert!(held(&r, "agent-1"), "{live}");
            stays(&r, "run-p", live).await;
            assert!(held(&r, "agent-1"), "{live}");
            mail_result(&home, CORR_P);
            assert!(!held(&r, "agent-1"), "{live}");
            if blocked {
                r.fake.set_permissions("agent-1", &[]);
            }
            finish(&mut set).await;
            assert_eq!(r.status("run-p"), "done", "{live}");
            assert_eq!(r.started_tasks(), vec![p_prompt()], "{live}");
        }
    }

    #[tokio::test]
    async fn probe_mail_and_run_times_that_differ_only_in_fraction_length_order_as_instants() {
        for (run_at, mail_at, reported) in [
            ("2026-10-14T14:00:05.3Z", "2026-10-14T14:00:05Z", false),
            ("2026-10-14T14:00:05Z", "2026-10-14T14:00:05.3Z", true),
            ("2026-10-14T14:00:05.12Z", "2026-10-14T14:00:05.1Z", false),
            ("2026-10-14T14:00:05.1Z", "2026-10-14T14:00:05.12Z", true),
            ("2026-10-14T14:00:05.3Z", "2026-10-14T14:00:05.300Z", true),
        ] {
            let case = format!("run {run_at}, mail {mail_at}");
            let (r, home, mut set) = live_on_a_held_leader(false, run_at).await;
            r.engine
                .insert_inbox_message("wd", CORR_P, "proj-1", "result", RESULT_BODY, mail_at)
                .unwrap();
            mail_result(&home, "corr-Y");
            assert_eq!(held(&r, "agent-1"), !reported, "{case}");
            if !reported {
                stays(&r, "run-p", "working").await;
                mail_result(&home, CORR_P);
                assert!(!held(&r, "agent-1"), "{case}");
            }
            finish(&mut set).await;
            assert_eq!(r.status("run-p"), "done", "{case}");
        }
    }

    async fn other_corrs_run_on_a_held_leader_then_unrelated_mail(
        run_at: &str,
        mail_at: &str,
        restart: bool,
    ) -> bool {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.add_leader(LEAD_A, "running", false);
        r.engine
            .set_hold(LEAD_A, "waiting on corr-X", Some(120), &now_rfc3339())
            .unwrap();
        let pane = format!("{PASEO_PANE_PREFIX}{LEAD_A}");
        open_on(&r, "run-x", "corr-X", &pane, "working", run_at);
        open_on(
            &r,
            "run-y",
            "corr-Y",
            &pane,
            "working",
            "2026-12-19T01:00:07Z",
        );
        let mut set = JoinSet::new();
        let r = if restart {
            let r = reopened(r, &db_of(&home));
            r.fake.state.lock().unwrap().no_providers = true;
            r.delivery.tick(&mut set).await;
            assert!(r.delivery.state.lock().unwrap().recovered);
            r
        } else {
            r
        };
        assert_eq!(r.status("run-x"), "working");
        assert_eq!(r.status("run-y"), "working");
        r.engine
            .insert_inbox_message("wd", "corr-X", "proj-1", "result", RESULT_BODY, mail_at)
            .unwrap();
        assert!(held(&r, LEAD_A));
        mail_result(&home, "corr-Y");
        let still = held(&r, LEAD_A);
        set.abort_all();
        still
    }

    #[tokio::test]
    async fn probe_another_corrs_result_mail_a_millisecond_or_more_off_its_run_decides_the_hold_across_a_restart(
    ) {
        for restart in [false, true] {
            for (mail_at, kept) in [
                ("2026-12-19T01:00:05.1224560Z", true),
                ("2026-12-19T01:00:05.1234566Z", false),
                ("2026-12-19T08:00:05.1244563+07:00", false),
            ] {
                let still = other_corrs_run_on_a_held_leader_then_unrelated_mail(
                    "2026-12-19T01:00:05.1234563Z",
                    mail_at,
                    restart,
                )
                .await;
                assert_eq!(still, kept, "restart={restart}, mail {mail_at}");
            }
        }
    }

    #[tokio::test]
    async fn another_corrs_result_mail_under_a_millisecond_before_its_run_keeps_the_hold_across_a_restart(
    ) {
        for restart in [false, true] {
            let still = other_corrs_run_on_a_held_leader_then_unrelated_mail(
                "2026-12-19T01:00:05.1234563Z",
                "2026-12-19T01:00:05.1234560Z",
                restart,
            )
            .await;
            assert!(
                still,
                "restart={restart}: lead-a released while corr-X has not reported since its run"
            );
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum Reopen {
        Never,
        BeforeMail,
        AfterMail,
    }

    async fn reopen_mid_probe(r: Rig, home: &tempfile::TempDir, set: &mut JoinSet<()>) -> Rig {
        let r = reopened(r, &db_of(home));
        r.fake.state.lock().unwrap().no_providers = true;
        r.delivery.tick(set).await;
        assert!(r.delivery.state.lock().unwrap().recovered);
        r
    }

    async fn hold_after_sibling_result(
        request: &str,
        mail_corr: &str,
        run_at: &str,
        mail_at: &str,
        reopen: Reopen,
    ) -> bool {
        let home = tempfile::tempdir().unwrap();
        let r = rig_on(SqliteStore::open(&db_of(&home)).unwrap(), Config::default());
        root_workspace(&r);
        r.fake.add_leader(LEAD_A, "running", false);
        r.engine
            .set_hold(LEAD_A, "waiting on run-w", Some(120), &now_rfc3339())
            .unwrap();
        let pane = format!("{PASEO_PANE_PREFIX}{LEAD_A}");
        open_on(&r, "run-w", request, &pane, "working", run_at);
        open_on(
            &r,
            "run-s",
            "corr-S",
            &pane,
            "working",
            "2026-12-19T01:00:09Z",
        );
        let mut set = JoinSet::new();
        let r = match reopen {
            Reopen::BeforeMail => reopen_mid_probe(r, &home, &mut set).await,
            _ => r,
        };
        r.engine
            .insert_inbox_message("wd", mail_corr, "proj-1", "result", RESULT_BODY, mail_at)
            .unwrap();
        let r = match reopen {
            Reopen::AfterMail => reopen_mid_probe(r, &home, &mut set).await,
            _ => r,
        };
        assert_eq!(r.status("run-w"), "working");
        assert_eq!(r.status("run-s"), "working");
        assert!(held(&r, LEAD_A));
        mail_result(&home, "corr-S");
        let still = held(&r, LEAD_A);
        set.abort_all();
        still
    }

    async fn sibling_hold_cases(request: &str, mail_corr: &str, cases: &[(&str, &str, bool)]) {
        let mut wrong = Vec::new();
        for reopen in [Reopen::Never, Reopen::BeforeMail, Reopen::AfterMail] {
            for &(run_at, mail_at, kept) in cases {
                let still =
                    hold_after_sibling_result(request, mail_corr, run_at, mail_at, reopen).await;
                if still != kept {
                    wrong.push(format!(
                        "{reopen:?}: run {run_at}, mail {mail_at}: held={still}, want {kept}"
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[tokio::test]
    async fn wg36t2_a_mail_a_third_of_a_millisecond_before_the_run_keeps_the_hold() {
        sibling_hold_cases(
            "corr-W",
            "corr-W",
            &[
                (
                    "2026-12-19T01:00:05.1243Z",
                    "2026-12-19T01:00:05.1240Z",
                    true,
                ),
                (
                    "2026-12-19T01:00:05.1240Z",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
                (
                    "2026-12-19T01:00:05.12400Z",
                    "2026-12-19T01:00:05.12370Z",
                    true,
                ),
                (
                    "2026-12-19T01:00:05.12370Z",
                    "2026-12-19T01:00:05.12400Z",
                    false,
                ),
                (
                    "2026-12-19T01:00:05.1243Z",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
                (
                    "2026-12-19T01:00:05.124300Z",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn wg36t2_offset_writings_of_the_same_instants_decide_the_hold_alike() {
        sibling_hold_cases(
            "corr-W",
            "corr-W",
            &[
                (
                    "2026-12-19T01:00:05.1243Z",
                    "2026-12-19T08:00:05.1240+07:00",
                    true,
                ),
                (
                    "2026-12-19T08:00:05.1243+07:00",
                    "2026-12-19T01:00:05.1240Z",
                    true,
                ),
                (
                    "2026-12-19T08:00:05.1243+07:00",
                    "2026-12-19T08:00:05.1240+07:00",
                    true,
                ),
                (
                    "2026-12-19T08:00:05.12400+07:00",
                    "2026-12-19T01:00:05.12370Z",
                    true,
                ),
                (
                    "2026-12-19T01:00:05.1240Z",
                    "2026-12-19T08:00:05.1243+07:00",
                    false,
                ),
                (
                    "2026-12-19T08:00:05.1240+07:00",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
                (
                    "2026-12-19T08:00:05.1243+07:00",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
            ],
        )
        .await;
    }

    #[tokio::test]
    async fn wg36t2_a_request_heads_mail_just_before_the_run_keeps_the_hold() {
        sibling_hold_cases(
            "head-w:r2",
            "head-w",
            &[
                (
                    "2026-12-19T01:00:05.1243Z",
                    "2026-12-19T08:00:05.1240+07:00",
                    true,
                ),
                (
                    "2026-12-19T01:00:05.1240Z",
                    "2026-12-19T01:00:05.1243Z",
                    false,
                ),
            ],
        )
        .await;
    }
}

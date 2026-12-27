use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, Time, UtcOffset};
use tokio::time::{interval_at, MissedTickBehavior};
use waggledance_core::config::{fleet_tier, Spend, UpkeepConfig, WorkloadTier, WORKLOAD_TIER_ENV};
use waggledance_core::domain::{Project, UpkeepDispatch, UpkeepTick};
use waggledance_core::process::{run_with_deadline, RunError, RunOutput};
use waggledance_core::worktree_sweep::{git, git_failure, is_upkeep_path, touched_paths};
use waggledance_core::{project_settings, Config, Engine};

use crate::intake::{Dispatcher, McpDispatcher};
use crate::notify::Notifier;

const FIRST_PASS_AFTER: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_CAP: usize = 1024 * 1024;
const DUE_EXIT: i32 = 10;
const REASON_CHARS: usize = 200;
const DAILY_WINDOW_HOURS: i64 = 24;
const NAMED_PATHS: usize = 5;
const WORKING_RUN_SCAN: usize = 200;
const DAILY_KINDS: [&str; 2] = ["knowledge", "verify"];
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueItem {
    pub kind: String,
    pub invoke: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    NoBee,
    NothingDue,
    Due(Vec<DueItem>),
    Skipped(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum KindOutcome {
    Dispatched { request_id: String, run_id: String },
    SameWindow { run_id: String },
    Running { run_id: String },
    Failed { detail: String },
    WouldDispatch { request_id: String },
    Deferred { reason: String },
    InvalidKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KindReport {
    pub kind: String,
    #[serde(flatten)]
    pub result: KindOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectReport {
    pub project: String,
    pub outcome: String,
    pub detail: String,
    pub kinds: Vec<KindReport>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub projects: Vec<ProjectReport>,
}

pub trait Prober {
    fn probe(&self, root: &Path) -> Probe;
    fn present_kinds(&self, root: &Path) -> Probe;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Changes {
    NotGit,
    Error(String),
    Paths(Vec<String>),
}

pub trait ChangeProber {
    fn changes(&self, root: &Path, now: OffsetDateTime) -> Changes;
}

#[derive(Deserialize)]
struct DueDoc {
    #[serde(default)]
    items: Vec<DueDocItem>,
}

#[derive(Deserialize)]
struct DueDocItem {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    invoke: String,
    #[serde(default)]
    due: bool,
    #[serde(default)]
    present: bool,
}

pub struct BeeProber;

fn run_bee(root: &Path) -> Result<RunOutput, Probe> {
    let bee = root.join(".bee").join("bin").join("bee");
    if !bee.is_file() {
        return Err(Probe::NoBee);
    }
    let mut cmd = std::process::Command::new(&bee);
    cmd.args(["upkeep", "due", "--json"]).current_dir(root);
    match run_with_deadline(&mut cmd, None, PROBE_TIMEOUT, PROBE_CAP) {
        Ok(out) => Ok(out),
        Err(RunError::Spawn(e)) => Err(Probe::Skipped(format!("could not run bee: {e}"))),
        Err(RunError::Timeout(secs)) => {
            Err(Probe::Skipped(format!("bee timed out after {secs} s")))
        }
    }
}

fn exit_skip(out: &RunOutput) -> Probe {
    match out.code {
        Some(code) => Probe::Skipped(format!(
            "bee exited {code}: {}",
            out.stderr
                .trim()
                .chars()
                .take(REASON_CHARS)
                .collect::<String>()
        )),
        None => Probe::Skipped("bee was killed by a signal".into()),
    }
}

fn items_where(out: &RunOutput, keep: fn(&DueDocItem) -> bool) -> Probe {
    match serde_json::from_slice::<DueDoc>(&out.stdout) {
        Ok(doc) => {
            let items: Vec<DueItem> = doc
                .items
                .into_iter()
                .filter(|i| keep(i) && !i.invoke.trim().is_empty())
                .map(|i| DueItem {
                    kind: i.kind,
                    invoke: i.invoke,
                })
                .collect();
            if items.is_empty() {
                Probe::NothingDue
            } else {
                Probe::Due(items)
            }
        }
        Err(e) => Probe::Skipped(format!("bee printed unparseable JSON: {e}")),
    }
}

impl Prober for BeeProber {
    fn probe(&self, root: &Path) -> Probe {
        let out = match run_bee(root) {
            Ok(out) => out,
            Err(probe) => return probe,
        };
        match out.code {
            Some(0) => Probe::NothingDue,
            Some(DUE_EXIT) => items_where(&out, |i| i.due),
            _ => exit_skip(&out),
        }
    }

    fn present_kinds(&self, root: &Path) -> Probe {
        let out = match run_bee(root) {
            Ok(out) => out,
            Err(probe) => return probe,
        };
        match out.code {
            Some(0) | Some(DUE_EXIT) => items_where(&out, |i| i.present),
            _ => exit_skip(&out),
        }
    }
}

pub fn enabled(cfg: &Config) -> bool {
    cfg.upkeep.as_ref().is_some_and(|u| u.interval_minutes > 0)
}

fn every(cfg: &Config) -> Duration {
    let minutes = cfg
        .upkeep
        .as_ref()
        .map_or(UpkeepConfig::default().interval_minutes, |u| {
            u.interval_minutes
        });
    Duration::from_secs(minutes.max(1) * 60)
}

fn window(now: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour()
    )
}

fn valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub(crate) fn opt_out(root: &Path) -> Option<String> {
    let (settings, _) = project_settings::load(root);
    if let Some(why) = settings.unreadable {
        return Some(why);
    }
    if settings.upkeep == Some(false) {
        return Some("upkeep = false in .waggledance.toml".into());
    }
    if settings.orchestration == Some(false) {
        return Some("orchestration = false in .waggledance.toml".into());
    }
    None
}

fn still_running(engine: &Engine, run_id: &str) -> bool {
    matches!(
        engine.get_run(run_id),
        Ok(Some(run)) if crate::orchestrate::RunStatus::terminal_from_stored(&run.status).is_none()
    )
}

pub(crate) struct Stamp<'a> {
    pub(crate) window: &'a str,
    pub(crate) at: &'a str,
    pub(crate) dry_run: bool,
    pub(crate) gate: Option<&'a Gate<'a>>,
}

struct Fleet {
    tier: WorkloadTier,
    dispatched: Cell<usize>,
}

pub(crate) struct Gate<'a> {
    fleet: WorkloadTier,
    project: WorkloadTier,
    busy: bool,
    dispatched: &'a Cell<usize>,
}

impl Gate<'_> {
    fn deferral(&self) -> Option<String> {
        if self.project.skips_busy_project() && self.busy {
            return Some(format!(
                "workload tier {}: project has a working run",
                self.project.name()
            ));
        }
        let used = self.dispatched.get();
        match self.fleet.per_pass_cap() {
            Some(cap) if used >= cap => Some(format!(
                "workload tier {}: {used} dispatches this pass",
                self.fleet.name()
            )),
            _ => None,
        }
    }
}

pub(crate) fn dispatch_kind(
    engine: &Engine,
    dispatcher: &dyn Dispatcher,
    project: &str,
    item: &DueItem,
    stamp: &Stamp,
    previous: Option<&UpkeepDispatch>,
) -> KindOutcome {
    let Stamp {
        window,
        at,
        dry_run,
        gate,
    } = *stamp;
    if !valid_kind(&item.kind) {
        return KindOutcome::InvalidKind;
    }
    let request_id = format!("upkeep-{project}-{}-{window}", item.kind);
    if let Some(prev) = previous {
        if still_running(engine, &prev.run_id) {
            return KindOutcome::Running {
                run_id: prev.run_id.clone(),
            };
        }
        if prev.request_id == request_id {
            return KindOutcome::SameWindow {
                run_id: prev.run_id.clone(),
            };
        }
    }
    if let Some(reason) = gate.and_then(Gate::deferral) {
        return KindOutcome::Deferred { reason };
    }
    if dry_run {
        return KindOutcome::WouldDispatch { request_id };
    }
    match dispatcher.dispatch(project, &item.invoke, &request_id) {
        Ok(run_id) => {
            if let Some(gate) = gate {
                gate.dispatched.set(gate.dispatched.get() + 1);
            }
            let recorded = engine.upsert_upkeep_dispatch(&UpkeepDispatch {
                project_id: project.to_string(),
                kind: item.kind.clone(),
                request_id: request_id.clone(),
                run_id: run_id.clone(),
                dispatched_at: at.to_string(),
            });
            match recorded {
                Ok(()) => KindOutcome::Dispatched { request_id, run_id },
                Err(e) => KindOutcome::Failed {
                    detail: format!("dispatched {run_id} but could not record it: {e}"),
                },
            }
        }
        Err(e) => KindOutcome::Failed {
            detail: e.to_string(),
        },
    }
}

fn summarize(kinds: &[KindReport]) -> (String, String) {
    let of = |wanted: fn(&KindOutcome) -> bool| -> Vec<&str> {
        kinds
            .iter()
            .filter(|k| wanted(&k.result))
            .map(|k| k.kind.as_str())
            .collect()
    };
    let failed: Vec<String> = kinds
        .iter()
        .filter_map(|k| match &k.result {
            KindOutcome::Failed { detail } => Some(format!("{}: {detail}", k.kind)),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        return ("failed".into(), failed.join("; "));
    }
    let dispatched = of(|r| matches!(r, KindOutcome::Dispatched { .. }));
    if !dispatched.is_empty() {
        return ("dispatched".into(), dispatched.join(", "));
    }
    let would = of(|r| matches!(r, KindOutcome::WouldDispatch { .. }));
    if !would.is_empty() {
        return ("would-dispatch".into(), would.join(", "));
    }
    let deferred: Vec<&str> = kinds
        .iter()
        .filter_map(|k| match &k.result {
            KindOutcome::Deferred { reason } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    if let Some(reason) = deferred.first() {
        return ("deferred".into(), (*reason).to_string());
    }
    let waiting = of(|r| {
        matches!(
            r,
            KindOutcome::Running { .. } | KindOutcome::SameWindow { .. }
        )
    });
    if !waiting.is_empty() {
        return ("running".into(), waiting.join(", "));
    }
    ("nothing-due".into(), String::new())
}

fn tick_project(
    engine: &Engine,
    prober: &dyn Prober,
    dispatcher: &dyn Dispatcher,
    project: &Project,
    stamp: &Stamp,
    dispatches: &[UpkeepDispatch],
    fleet: &Fleet,
) -> ProjectReport {
    let report = |outcome: &str, detail: String, kinds: Vec<KindReport>| ProjectReport {
        project: project.id.clone(),
        outcome: outcome.into(),
        detail,
        kinds,
    };
    if let Some(why) = opt_out(&project.root_path) {
        return report("opted-out", why, Vec::new());
    }
    match prober.probe(&project.root_path) {
        Probe::NoBee => report("no-bee", String::new(), Vec::new()),
        Probe::NothingDue => report("nothing-due", String::new(), Vec::new()),
        Probe::Skipped(reason) => {
            tracing::warn!("upkeep: {} skipped: {reason}", project.id);
            report("skipped", reason, Vec::new())
        }
        Probe::Due(items) => {
            let (settings, _) = project_settings::load(&project.root_path);
            let (tier, _) = project_settings::project_tier(&settings, fleet.tier);
            let gate = Gate {
                fleet: fleet.tier,
                project: tier,
                busy: tier.skips_busy_project() && has_working_run(engine, &project.id),
                dispatched: &fleet.dispatched,
            };
            let kinds: Vec<KindReport> = items
                .iter()
                .map(|item| KindReport {
                    kind: item.kind.clone(),
                    result: dispatch_kind(
                        engine,
                        dispatcher,
                        &project.id,
                        item,
                        &Stamp {
                            window: stamp.window,
                            at: stamp.at,
                            dry_run: false,
                            gate: Some(&gate),
                        },
                        dispatches
                            .iter()
                            .find(|d| d.project_id == project.id && d.kind == item.kind),
                    ),
                })
                .collect();
            let (outcome, detail) = summarize(&kinds);
            report(&outcome, detail, kinds)
        }
    }
}

pub(crate) fn record_tick(engine: &Engine, project: &str, at: &str, outcome: &str, detail: &str) {
    let recorded = engine.upsert_upkeep_tick(&UpkeepTick {
        project_id: project.to_string(),
        ticked_at: at.to_string(),
        outcome: outcome.to_string(),
        detail: detail.to_string(),
    });
    if let Err(e) = recorded {
        tracing::warn!("upkeep: {project} tick not recorded: {e}");
    }
}

fn has_working_run(engine: &Engine, project: &str) -> bool {
    engine
        .list_runs(project, WORKING_RUN_SCAN)
        .map(|runs| runs.iter().any(|r| r.status == "working"))
        .unwrap_or(false)
}

#[cfg(test)]
pub fn pass(
    engine: &Engine,
    prober: &dyn Prober,
    dispatcher: &dyn Dispatcher,
    now: OffsetDateTime,
) -> Result<Report> {
    pass_with_env(engine, prober, dispatcher, now, None)
}

pub fn pass_with_env(
    engine: &Engine,
    prober: &dyn Prober,
    dispatcher: &dyn Dispatcher,
    now: OffsetDateTime,
    tier_env: Option<&str>,
) -> Result<Report> {
    let at = now.format(&Rfc3339)?;
    let window = window(now);
    let mut report = Report::default();
    let (fleet, _, warnings) = fleet_tier(tier_env, &engine.config);
    for warning in warnings {
        tracing::warn!("upkeep: {warning}");
    }
    let fleet = Fleet {
        tier: fleet,
        dispatched: Cell::new(0),
    };
    for project in engine.list_projects()? {
        let dispatches = engine.list_upkeep_dispatches().unwrap_or_default();
        let done = tick_project(
            engine,
            prober,
            dispatcher,
            &project,
            &Stamp {
                window: &window,
                at: &at,
                dry_run: false,
                gate: None,
            },
            &dispatches,
            &fleet,
        );
        record_tick(engine, &project.id, &at, &done.outcome, &done.detail);
        report.projects.push(done);
    }
    Ok(report)
}

pub fn run_pass(engine: &Engine) -> Result<Report> {
    pass_with_env(
        engine,
        &BeeProber,
        &McpDispatcher { engine },
        OffsetDateTime::now_utc(),
        std::env::var(WORKLOAD_TIER_ENV).ok().as_deref(),
    )
}

pub async fn run(engine: Arc<Engine>) {
    let mut ticks = interval_at(
        tokio::time::Instant::now() + FIRST_PASS_AFTER,
        every(&engine.config),
    );
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let e = engine.clone();
        match tokio::task::spawn_blocking(move || run_pass(&e)).await {
            Ok(Ok(report)) => tracing::info!(
                "upkeep pass: {} projects, {} dispatched",
                report.projects.len(),
                report
                    .projects
                    .iter()
                    .flat_map(|p| &p.kinds)
                    .filter(|k| matches!(k.result, KindOutcome::Dispatched { .. }))
                    .count()
            ),
            Ok(Err(e)) => tracing::warn!("upkeep pass failed: {e}"),
            Err(e) => tracing::warn!("upkeep pass task failed: {e}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailySchedule {
    pub hour: u8,
    pub minute: u8,
    pub offset: UtcOffset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Daily {
    Off,
    On(DailySchedule),
    Invalid(String),
}

fn two_digits(text: &str) -> Option<u8> {
    if text.len() == 2 && text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn parse_clock(text: &str) -> Result<(u8, u8), String> {
    let bad = || format!("daily_at {text:?} is not HH:MM");
    let (h, m) = text.trim().split_once(':').ok_or_else(bad)?;
    match (two_digits(h), two_digits(m)) {
        (Some(h), Some(m)) if h < 24 && m < 60 => Ok((h, m)),
        _ => Err(bad()),
    }
}

fn parse_offset(text: &str) -> Result<UtcOffset, String> {
    let bad = || format!("daily_utc_offset {text:?} is not +HH:MM");
    let text = text.trim();
    let sign: i8 = match text.chars().next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => return Err(bad()),
    };
    let (h, m) = text[1..].split_once(':').ok_or_else(bad)?;
    let (h, m) = match (two_digits(h), two_digits(m)) {
        (Some(h), Some(m)) if m < 60 => (h as i8, m as i8),
        _ => return Err(bad()),
    };
    UtcOffset::from_hms(sign * h, sign * m, 0).map_err(|_| bad())
}

pub(crate) fn configured_offset(cfg: &Config) -> Result<UtcOffset, String> {
    match cfg
        .upkeep
        .as_ref()
        .and_then(|u| u.daily_utc_offset.as_deref())
    {
        Some(text) => parse_offset(text),
        None => Ok(UtcOffset::UTC),
    }
}

pub fn daily(cfg: &Config) -> Daily {
    let Some(at) = cfg.upkeep.as_ref().and_then(|u| u.daily_at.as_deref()) else {
        return Daily::Off;
    };
    match (parse_clock(at), configured_offset(cfg)) {
        (Ok((hour, minute)), Ok(offset)) => Daily::On(DailySchedule {
            hour,
            minute,
            offset,
        }),
        (Err(why), _) | (_, Err(why)) => Daily::Invalid(why),
    }
}

pub fn manual_schedule(cfg: &Config) -> Result<DailySchedule, String> {
    let offset = configured_offset(cfg)?;
    Ok(match daily(cfg) {
        Daily::On(schedule) => schedule,
        _ => DailySchedule {
            hour: 0,
            minute: 0,
            offset,
        },
    })
}

pub fn next_daily(now: OffsetDateTime, schedule: &DailySchedule) -> OffsetDateTime {
    let local = now.to_offset(schedule.offset);
    let at = Time::from_hms(schedule.hour, schedule.minute, 0).unwrap_or(Time::MIDNIGHT);
    let today = local.replace_time(at);
    if today > local {
        today
    } else {
        today + time::Duration::days(1)
    }
}

fn offset_text(offset: UtcOffset) -> String {
    format!(
        "{}{:02}:{:02}",
        if offset.is_negative() { '-' } else { '+' },
        offset.whole_hours().abs(),
        offset.minutes_past_hour().abs()
    )
}

fn day_in(offset: UtcOffset, now: OffsetDateTime) -> String {
    let local = now.to_offset(offset);
    format!(
        "{:04}{:02}{:02}",
        local.year(),
        u8::from(local.month()),
        local.day()
    )
}

pub struct GitChangeProber;

impl GitChangeProber {
    fn probe(&self, root: &Path, now: OffsetDateTime) -> Result<Changes, String> {
        let top = git(
            root,
            &["rev-parse", "--is-inside-work-tree", "--show-toplevel"],
        )?;
        let top_text = String::from_utf8_lossy(&top.stdout).into_owned();
        let mut lines = top_text.lines();
        if !top.ok {
            let why = git_failure(&top);
            return if why.contains("not a git repository") {
                Ok(Changes::NotGit)
            } else {
                Err(why)
            };
        }
        let (Some("true"), Some(toplevel)) = (lines.next(), lines.next()) else {
            return Ok(Changes::NotGit);
        };
        let since = now - time::Duration::hours(DAILY_WINDOW_HOURS);
        let since_arg = format!("--since=@{}", since.unix_timestamp());
        let log = git(
            root,
            &["log", "--no-merges", &since_arg, "--format=", "--name-only"],
        )?;
        let mut paths: BTreeSet<String> = BTreeSet::new();
        if log.ok {
            paths.extend(
                String::from_utf8_lossy(&log.stdout)
                    .lines()
                    .filter(|l| !l.is_empty() && !is_upkeep_path(l))
                    .map(str::to_string),
            );
        } else if !git_failure(&log).contains("does not have any commits") {
            return Err(git_failure(&log));
        }
        paths.extend(touched_paths(Path::new(toplevel), SystemTime::from(since))?);
        Ok(Changes::Paths(paths.into_iter().collect()))
    }
}

impl ChangeProber for GitChangeProber {
    fn changes(&self, root: &Path, now: OffsetDateTime) -> Changes {
        self.probe(root, now).unwrap_or_else(Changes::Error)
    }
}

fn daily_task(invoke: &str, paths: &[String], since: &str) -> String {
    let named = paths
        .iter()
        .take(NAMED_PATHS)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let more = paths.len().saturating_sub(NAMED_PATHS);
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!(
        "{invoke}\n\nThis is the daily upkeep run: {} source path(s) changed since {since} ({named}{more}). Run the full pass even when `bee upkeep due` says nothing is due.",
        paths.len()
    )
}

struct DailyRun<'a> {
    engine: &'a Engine,
    prober: &'a dyn Prober,
    changes: &'a dyn ChangeProber,
    dispatcher: &'a dyn Dispatcher,
    now: OffsetDateTime,
    since: String,
    day: String,
    at: String,
    dry_run: bool,
}

fn daily_project(
    run: &DailyRun,
    project: &Project,
    dispatches: &[UpkeepDispatch],
) -> ProjectReport {
    let report = |outcome: &str, detail: String, kinds: Vec<KindReport>| ProjectReport {
        project: project.id.clone(),
        outcome: outcome.into(),
        detail,
        kinds,
    };
    let skipped = |why: String| report("skipped", why, Vec::new());
    if let Some(why) = opt_out(&project.root_path) {
        return report("opted-out", why, Vec::new());
    }
    let paths = match run.changes.changes(&project.root_path, run.now) {
        Changes::NotGit => return skipped("not a git repository".into()),
        Changes::Error(why) => return skipped(format!("git error: {why}")),
        Changes::Paths(paths) if paths.is_empty() => {
            return report("unchanged", String::new(), Vec::new())
        }
        Changes::Paths(paths) => paths,
    };
    let items = match run.prober.present_kinds(&project.root_path) {
        Probe::NoBee => return report("no-bee", String::new(), Vec::new()),
        Probe::Skipped(why) => return skipped(format!("bee error: {why}")),
        Probe::NothingDue => return skipped("no upkeep kind present".into()),
        Probe::Due(items) => items,
    };
    let (items, ignored): (Vec<DueItem>, Vec<DueItem>) = items
        .into_iter()
        .partition(|item| DAILY_KINDS.contains(&item.kind.as_str()));
    let ignored = if ignored.is_empty() {
        String::new()
    } else {
        let names: Vec<&str> = ignored.iter().map(|item| item.kind.as_str()).collect();
        format!("not run daily: {}", names.join(", "))
    };
    let with_ignored = |detail: String| match (detail.is_empty(), ignored.is_empty()) {
        (_, true) => detail,
        (true, false) => ignored.clone(),
        (false, false) => format!("{detail}; {ignored}"),
    };
    if items.is_empty() {
        return skipped(with_ignored("no knowledge or verify upkeep present".into()));
    }
    let kinds: Vec<KindReport> = items
        .iter()
        .map(|item| KindReport {
            kind: item.kind.clone(),
            result: dispatch_kind(
                run.engine,
                run.dispatcher,
                &project.id,
                &DueItem {
                    kind: item.kind.clone(),
                    invoke: daily_task(&item.invoke, &paths, &run.since),
                },
                &Stamp {
                    window: &run.day,
                    at: &run.at,
                    dry_run: run.dry_run,
                    gate: None,
                },
                dispatches
                    .iter()
                    .find(|d| d.project_id == project.id && d.kind == item.kind),
            ),
        })
        .collect();
    match summarize(&kinds) {
        (outcome, _) if outcome == "nothing-due" => {
            let mut done = skipped(with_ignored("no valid upkeep kind".into()));
            done.kinds = kinds;
            done
        }
        (outcome, detail) => report(&outcome, with_ignored(detail), kinds),
    }
}

pub fn daily_pass(
    engine: &Engine,
    prober: &dyn Prober,
    changes: &dyn ChangeProber,
    dispatcher: &dyn Dispatcher,
    now: OffsetDateTime,
    schedule: &DailySchedule,
    dry_run: bool,
) -> Result<Report> {
    let since = (now - time::Duration::hours(DAILY_WINDOW_HOURS)).to_offset(schedule.offset);
    let run = DailyRun {
        engine,
        prober,
        changes,
        dispatcher,
        now,
        since: since.format(&Rfc3339)?,
        day: format!("daily-{}", day_in(schedule.offset, now)),
        at: now.format(&Rfc3339)?,
        dry_run,
    };
    let mut report = Report::default();
    for project in engine.list_projects()? {
        let dispatches = engine.list_upkeep_dispatches().unwrap_or_default();
        let done = daily_project(&run, &project, &dispatches);
        if !dry_run {
            record_tick(
                engine,
                &project.id,
                &run.at,
                &done.outcome,
                &format!("daily: {}", done.detail),
            );
        }
        report.projects.push(done);
    }
    Ok(report)
}

pub fn run_daily_pass(
    engine: &Engine,
    now: OffsetDateTime,
    schedule: &DailySchedule,
    dry_run: bool,
) -> Result<Report> {
    daily_pass(
        engine,
        &BeeProber,
        &GitChangeProber,
        &McpDispatcher { engine },
        now,
        schedule,
        dry_run,
    )
}

pub fn daily_summary(report: &Report) -> (String, Option<String>) {
    const ORDER: [&str; 7] = [
        "dispatched",
        "running",
        "failed",
        "skipped",
        "no-bee",
        "unchanged",
        "opted-out",
    ];
    let of = |outcome: &str| -> Vec<&ProjectReport> {
        report
            .projects
            .iter()
            .filter(|p| p.outcome == outcome)
            .collect()
    };
    let counts: Vec<String> = ORDER
        .iter()
        .filter(|o| !of(o).is_empty())
        .map(|o| format!("{} {o}", of(o).len()))
        .collect();
    let line = format!(
        "daily upkeep: {} projects, {}",
        report.projects.len(),
        if counts.is_empty() {
            "none".to_string()
        } else {
            counts.join(", ")
        }
    );
    let groups: Vec<String> = ORDER[..5]
        .iter()
        .filter(|o| !of(o).is_empty())
        .map(|o| {
            let items: Vec<String> = of(o)
                .iter()
                .map(|p| {
                    if p.detail.is_empty() {
                        p.project.clone()
                    } else {
                        format!("{} ({})", p.project, p.detail)
                    }
                })
                .collect();
            format!("{o}: {}", items.join("; "))
        })
        .collect();
    let message = (!groups.is_empty()).then(|| format!("{line}\n{}", groups.join("\n")));
    (line, message)
}

pub async fn run_daily(engine: Arc<Engine>, notifier: Arc<dyn Notifier>) {
    let Daily::On(schedule) = daily(&engine.config) else {
        return;
    };
    loop {
        let now = OffsetDateTime::now_utc();
        let next = next_daily(now, &schedule);
        tokio::time::sleep((next - now).unsigned_abs()).await;
        let at = OffsetDateTime::now_utc().max(next);
        let e = engine.clone();
        match tokio::task::spawn_blocking(move || run_daily_pass(&e, at, &schedule, false)).await {
            Ok(Ok(report)) => {
                let (line, message) = daily_summary(&report);
                tracing::info!("{line}");
                if let Some(message) = message {
                    if let Err(e) = notifier.send("upkeep", &message).await {
                        tracing::warn!("daily upkeep notice not sent: {e}");
                    }
                }
            }
            Ok(Err(e)) => tracing::warn!("daily upkeep pass failed: {e}"),
            Err(e) => tracing::warn!("daily upkeep pass task failed: {e}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum DailyStatus {
    Off,
    On {
        at: String,
        utc_offset: String,
        next_utc: String,
        next_local: String,
    },
    Invalid {
        reason: String,
    },
}

pub fn daily_status(cfg: &Config, now: OffsetDateTime) -> DailyStatus {
    match daily(cfg) {
        Daily::Off => DailyStatus::Off,
        Daily::Invalid(reason) => DailyStatus::Invalid { reason },
        Daily::On(schedule) => {
            let next = next_daily(now, &schedule);
            let rfc = |t: OffsetDateTime| t.format(&Rfc3339).unwrap_or_default();
            DailyStatus::On {
                at: format!("{:02}:{:02}", schedule.hour, schedule.minute),
                utc_offset: offset_text(schedule.offset),
                next_utc: rfc(next.to_offset(UtcOffset::UTC)),
                next_local: rfc(next),
            }
        }
    }
}

fn daily_line(status: &DailyStatus) -> String {
    match status {
        DailyStatus::Off => "daily: off".into(),
        DailyStatus::Invalid { reason } => format!("daily: invalid {reason}"),
        DailyStatus::On {
            at,
            utc_offset,
            next_utc,
            next_local,
        } => format!("daily: on at {at} {utc_offset}, next {next_utc} ({next_local})"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DispatchView {
    pub kind: String,
    pub request_id: String,
    pub run_id: String,
    pub run_status: String,
    pub dispatched_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectView {
    pub project: String,
    pub ticked_at: Option<String>,
    pub outcome: Option<String>,
    pub detail: Option<String>,
    pub dispatches: Vec<DispatchView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    pub enabled: bool,
    pub interval_minutes: Option<u64>,
    pub daily: DailyStatus,
    pub last_tick: Option<String>,
    pub projects: Vec<ProjectView>,
    pub limits: LimitsView,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LimitsView {
    pub active_global: u32,
    pub max_active_global: Option<u32>,
    pub active_per_project: std::collections::BTreeMap<String, u32>,
    pub max_active_per_project: Option<u32>,
    pub active_upkeep: u32,
    pub max_active_upkeep: Option<u32>,
    pub daily_budget_usd: Option<f64>,
    pub spent_today_usd: Option<f64>,
    pub warning: Option<String>,
}

fn limits_view(engine: &Engine) -> Result<LimitsView> {
    let limits = &engine.config.limits;
    let load = engine.active_load()?;
    let spend = match limits.daily_budget_usd {
        Some(_) => engine
            .spend_since(&crate::delivery::day_start_rfc3339())
            .unwrap_or(Spend::Unknown),
        None => Spend::Unknown,
    };
    let unenforced = limits
        .daily_budget_usd
        .is_some_and(|budget| !spend.enforced(budget));
    let warning = unenforced.then(|| {
        "daily_budget_usd is set but run cost is unknown: budget not enforced".to_string()
    });
    Ok(LimitsView {
        active_global: load.global,
        max_active_global: limits.max_active_global,
        active_per_project: load.projects,
        max_active_per_project: limits.max_active_per_project,
        active_upkeep: load.upkeep,
        max_active_upkeep: limits.max_active_upkeep,
        daily_budget_usd: limits.daily_budget_usd,
        spent_today_usd: match spend {
            Spend::Known(v) => Some(v),
            Spend::AtLeast(_) | Spend::Unknown => None,
        },
        warning,
    })
}

impl LimitsView {
    fn any_cap(&self) -> bool {
        self.max_active_global.is_some()
            || self.max_active_per_project.is_some()
            || self.max_active_upkeep.is_some()
            || self.daily_budget_usd.is_some()
    }
}

pub fn limits_lines(view: &LimitsView) -> Vec<String> {
    let cap = |max: Option<u32>| max.map_or("unlimited".to_string(), |m| m.to_string());
    let mut lines = vec![format!(
        "limits: active {}/{} global, {}/{} upkeep, {} per project",
        view.active_global,
        cap(view.max_active_global),
        view.active_upkeep,
        cap(view.max_active_upkeep),
        cap(view.max_active_per_project),
    )];
    for (project, n) in &view.active_per_project {
        lines.push(format!(
            "  {project}: {n}/{} active",
            cap(view.max_active_per_project)
        ));
    }
    if let Some(budget) = view.daily_budget_usd {
        lines.push(match view.spent_today_usd {
            Some(spent) => format!("  budget: {spent} of {budget} USD today"),
            None => format!("  budget: {budget} USD/day, spent unknown"),
        });
    }
    if let Some(warning) = &view.warning {
        lines.push(format!("  warning: {warning}"));
    }
    lines
}

pub fn status(engine: &Engine) -> Result<Status> {
    let ticks = engine.list_upkeep_ticks()?;
    let dispatches = engine.list_upkeep_dispatches()?;
    let mut projects: Vec<ProjectView> = Vec::new();
    for project in engine.list_projects()? {
        let tick = ticks.iter().find(|t| t.project_id == project.id);
        let views: Vec<DispatchView> = dispatches
            .iter()
            .filter(|d| d.project_id == project.id)
            .map(|d| DispatchView {
                kind: d.kind.clone(),
                request_id: d.request_id.clone(),
                run_id: d.run_id.clone(),
                run_status: match engine.get_run(&d.run_id) {
                    Ok(Some(run)) => run.status,
                    Ok(None) => "unknown".into(),
                    Err(_) => "unreadable".into(),
                },
                dispatched_at: d.dispatched_at.clone(),
            })
            .collect();
        if tick.is_none() && views.is_empty() {
            continue;
        }
        projects.push(ProjectView {
            project: project.id,
            ticked_at: tick.map(|t| t.ticked_at.clone()),
            outcome: tick.map(|t| t.outcome.clone()),
            detail: tick.map(|t| t.detail.clone()).filter(|d| !d.is_empty()),
            dispatches: views,
        });
    }
    Ok(Status {
        enabled: enabled(&engine.config),
        interval_minutes: engine
            .config
            .upkeep
            .as_ref()
            .filter(|_| enabled(&engine.config))
            .map(|u| u.interval_minutes),
        daily: daily_status(&engine.config, OffsetDateTime::now_utc()),
        last_tick: ticks.iter().map(|t| t.ticked_at.clone()).max(),
        projects,
        limits: limits_view(engine)?,
    })
}

pub fn status_lines(status: &Status) -> Vec<String> {
    let mut lines = vec![match status.interval_minutes {
        Some(m) => format!("upkeep: on, every {m} min"),
        None => "upkeep: off".to_string(),
    }];
    lines.push(daily_line(&status.daily));
    lines.push(format!(
        "  last tick: {}",
        status.last_tick.as_deref().unwrap_or("never")
    ));
    for p in &status.projects {
        let detail = p
            .detail
            .as_deref()
            .map(|d| format!(" ({d})"))
            .unwrap_or_default();
        lines.push(format!(
            "  {}: {} at {}{detail}",
            p.project,
            p.outcome.as_deref().unwrap_or("never ticked"),
            p.ticked_at.as_deref().unwrap_or("-")
        ));
        for d in &p.dispatches {
            lines.push(format!(
                "    {}: {} run {} {} at {}",
                d.kind, d.request_id, d.run_id, d.run_status, d.dispatched_at
            ));
        }
    }
    if status.limits.any_cap() {
        lines.extend(limits_lines(&status.limits));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use std::cell::RefCell;
    use waggledance_core::domain::Run;
    use waggledance_core::worktree_sweep::status_entries;
    use waggledance_core::SqliteStore;

    struct Canned(Probe);

    impl Prober for Canned {
        fn probe(&self, _root: &Path) -> Probe {
            self.0.clone()
        }

        fn present_kinds(&self, _root: &Path) -> Probe {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct Recording {
        calls: RefCell<Vec<(String, String, String)>>,
        fail: bool,
    }

    impl Dispatcher for Recording {
        fn dispatch(&self, project: &str, task: &str, request_id: &str) -> Result<String> {
            if self.fail {
                return Err(anyhow!("paseo is down"));
            }
            self.calls.borrow_mut().push((
                project.to_string(),
                task.to_string(),
                request_id.to_string(),
            ));
            Ok(format!("run-{}", self.calls.borrow().len()))
        }
    }

    fn engine() -> (Engine, String, tempfile::TempDir) {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let dir = tempfile::Builder::new().prefix("alpha").tempdir().unwrap();
        let project = engine.register(dir.path(), Some("alpha")).unwrap();
        (engine, project.id, dir)
    }

    fn due(kind: &str) -> Probe {
        Probe::Due(vec![DueItem {
            kind: kind.into(),
            invoke: format!("run the {kind}"),
        }])
    }

    fn put_run(engine: &Engine, id: &str, project: &str, status: &str) {
        engine
            .insert_run(
                &Run {
                    id: id.into(),
                    project_id: project.into(),
                    pane_id: "paseo:lead".into(),
                    preset_label: None,
                    task: "t".into(),
                    baseline: String::new(),
                    marker: String::new(),
                    status: status.into(),
                    created_at: "2026-11-22T10:00:00Z".into(),
                    updated_at: "2026-11-22T10:00:00Z".into(),
                },
                None,
            )
            .unwrap();
    }

    fn at(text: &str) -> OffsetDateTime {
        OffsetDateTime::parse(text, &Rfc3339).unwrap()
    }

    #[test]
    fn an_exit_10_item_is_dispatched_to_the_leader_with_the_hourly_request_id() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, project);
        assert_eq!(calls[0].1, "run the curator");
        assert_eq!(calls[0].2, format!("upkeep-{project}-curator-2026112210"));
        assert_eq!(report.projects[0].outcome, "dispatched");
        assert_eq!(
            report.projects[0].kinds[0].result,
            KindOutcome::Dispatched {
                request_id: calls[0].2.clone(),
                run_id: "run-1".into()
            }
        );
        let stored = engine.list_upkeep_dispatches().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].run_id, "run-1");
        assert_eq!(stored[0].dispatched_at, "2026-11-22T10:05:00Z");
        let ticks = engine.list_upkeep_ticks().unwrap();
        assert_eq!(ticks.len(), 1);
        assert_eq!(ticks[0].outcome, "dispatched");
    }

    #[test]
    fn a_second_pass_in_the_same_hour_sends_nothing_new() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        put_run(&engine, "run-1", &project, "done");
        let again = pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:50:00Z"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            again.projects[0].kinds[0].result,
            KindOutcome::SameWindow {
                run_id: "run-1".into()
            }
        );
        assert_eq!(again.projects[0].outcome, "running");
    }

    fn fleet_of(n: usize) -> (Engine, Vec<String>, Vec<tempfile::TempDir>) {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let mut ids = Vec::new();
        let mut dirs = Vec::new();
        for i in 0..n {
            let dir = tempfile::Builder::new().prefix("proj").tempdir().unwrap();
            let name = format!("p{i}");
            ids.push(engine.register(dir.path(), Some(&name)).unwrap().id);
            dirs.push(dir);
        }
        (engine, ids, dirs)
    }

    fn kinds_of(report: &Report) -> Vec<&KindOutcome> {
        report
            .projects
            .iter()
            .flat_map(|p| p.kinds.iter().map(|k| &k.result))
            .collect()
    }

    fn deferred(report: &Report) -> Vec<&str> {
        kinds_of(report)
            .into_iter()
            .filter_map(|k| match k {
                KindOutcome::Deferred { reason } => Some(reason.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn aggressive_dispatches_every_due_project_even_with_a_working_run() {
        let (engine, ids, _dirs) = fleet_of(5);
        put_run(&engine, "busy", &ids[0], "working");
        let dispatcher = Recording::default();
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            None,
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 5);
        assert!(deferred(&report).is_empty());
    }

    #[test]
    fn standard_caps_at_three_and_the_rest_stay_due() {
        let (engine, _ids, _dirs) = fleet_of(5);
        let dispatcher = Recording::default();
        let now = at("2026-11-22T10:15:00Z");
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            now,
            Some("standard"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 3);
        let reasons = deferred(&report);
        assert_eq!(reasons.len(), 2);
        assert_eq!(reasons[0], "workload tier standard: 3 dispatches this pass");
        let dispatches = engine.list_upkeep_dispatches().unwrap();
        assert_eq!(dispatches.len(), 3);
        let later = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            now,
            Some("standard"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 5);
        assert_eq!(deferred(&later).len(), 0);
    }

    #[test]
    fn conservative_caps_at_one_per_pass() {
        let (engine, _ids, _dirs) = fleet_of(3);
        let dispatcher = Recording::default();
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            Some("conservative"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            deferred(&report),
            vec![
                "workload tier conservative: 1 dispatches this pass",
                "workload tier conservative: 1 dispatches this pass"
            ]
        );
        assert!(report
            .projects
            .iter()
            .any(|p| p.outcome == "deferred" && p.detail.contains("conservative")));
    }

    #[test]
    fn a_non_aggressive_tier_defers_a_project_with_a_working_run() {
        let (engine, ids, _dirs) = fleet_of(2);
        put_run(&engine, "busy", &ids[0], "working");
        let dispatcher = Recording::default();
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            Some("standard"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            deferred(&report),
            vec!["workload tier standard: project has a working run"]
        );
        assert!(engine.list_upkeep_dispatches().unwrap().len() == 1);
    }

    #[test]
    fn a_project_tier_decides_the_busy_rule_and_the_fleet_tier_the_cap() {
        let (engine, ids, dirs) = fleet_of(2);
        put_run(&engine, "busy", &ids[0], "working");
        std::fs::write(
            dirs[0].path().join(".waggledance.toml"),
            "workload_tier = \"standard\"\n",
        )
        .unwrap();
        let dispatcher = Recording::default();
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            None,
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            deferred(&report),
            vec!["workload tier standard: project has a working run"]
        );
    }

    #[test]
    fn a_config_tier_applies_and_an_unknown_env_falls_through_to_it() {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        config.fleet.workload_tier = Some("conservative".into());
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let dirs: Vec<_> = (0..2)
            .map(|i| {
                let dir = tempfile::Builder::new().prefix("proj").tempdir().unwrap();
                engine.register(dir.path(), Some(&format!("c{i}"))).unwrap();
                dir
            })
            .collect();
        let dispatcher = Recording::default();
        pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            Some("turbo"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(dirs.len(), 2);
    }

    #[test]
    fn conservative_dispatches_one_of_five_and_drains_the_rest_over_later_passes() {
        let (engine, _ids, _dirs) = fleet_of(5);
        let dispatcher = Recording::default();
        let now = at("2026-11-22T10:15:00Z");
        let mut per_pass = Vec::new();
        for _ in 0..6 {
            let before = dispatcher.calls.borrow().len();
            let report = pass_with_env(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                now,
                Some("conservative"),
            )
            .unwrap();
            per_pass.push((
                dispatcher.calls.borrow().len() - before,
                deferred(&report).len(),
            ));
        }
        assert_eq!(
            per_pass,
            vec![(1, 4), (1, 3), (1, 2), (1, 1), (1, 0), (0, 0)]
        );
        assert_eq!(engine.list_upkeep_dispatches().unwrap().len(), 5);
    }

    #[test]
    fn an_env_tier_overrides_the_config_tier_for_the_pass() {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        config.fleet.workload_tier = Some("conservative".into());
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        let _dirs: Vec<_> = (0..5)
            .map(|i| {
                let dir = tempfile::Builder::new().prefix("proj").tempdir().unwrap();
                engine.register(dir.path(), Some(&format!("e{i}"))).unwrap();
                dir
            })
            .collect();
        let dispatcher = Recording::default();
        let report = pass_with_env(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:15:00Z"),
            Some("aggressive"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 5);
        assert!(deferred(&report).is_empty());
    }

    #[test]
    fn a_busy_project_is_deferred_under_standard_and_dispatched_under_aggressive() {
        let outcome = |tier: Option<&str>| {
            let (engine, ids, _dirs) = fleet_of(1);
            put_run(&engine, "busy", &ids[0], "working");
            let dispatcher = Recording::default();
            let report = pass_with_env(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T10:15:00Z"),
                tier,
            )
            .unwrap();
            let calls = dispatcher.calls.borrow().len();
            (calls, report.projects[0].outcome.clone())
        };
        assert_eq!(outcome(Some("standard")), (0, "deferred".to_string()));
        assert_eq!(outcome(Some("conservative")), (0, "deferred".to_string()));
        assert_eq!(outcome(Some("aggressive")), (1, "dispatched".to_string()));
        assert_eq!(outcome(None), (1, "dispatched".to_string()));
    }

    #[test]
    fn the_next_hour_dispatches_again_once_the_earlier_run_finished() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        put_run(&engine, "run-1", &project, "done");
        pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T11:05:00Z"),
        )
        .unwrap();
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].2, format!("upkeep-{project}-curator-2026112211"));
        assert_eq!(engine.list_upkeep_dispatches().unwrap()[0].run_id, "run-2");
    }

    #[test]
    fn a_kind_whose_last_run_is_open_is_not_dispatched() {
        for status in ["queued", "pending", "working", "mystery"] {
            let (engine, project, _dir) = engine();
            let dispatcher = Recording::default();
            pass(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T10:05:00Z"),
            )
            .unwrap();
            put_run(&engine, "run-1", &project, status);
            let next = pass(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T11:05:00Z"),
            )
            .unwrap();
            assert_eq!(dispatcher.calls.borrow().len(), 1, "{status}");
            assert_eq!(
                next.projects[0].kinds[0].result,
                KindOutcome::Running {
                    run_id: "run-1".into()
                }
            );
        }
    }

    #[test]
    fn a_finished_run_in_an_earlier_hour_dispatches_again_in_a_new_hour() {
        for status in ["done", "blocked", "timeout", "lost"] {
            let (engine, project, _dir) = engine();
            let dispatcher = Recording::default();
            pass(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T10:05:00Z"),
            )
            .unwrap();
            put_run(&engine, "run-1", &project, status);
            pass(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T11:05:00Z"),
            )
            .unwrap();
            assert_eq!(dispatcher.calls.borrow().len(), 2, "{status}");
        }
    }

    #[test]
    fn a_missing_run_row_does_not_count_as_running() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        for time in ["2026-11-22T10:05:00Z", "2026-11-22T11:05:00Z"] {
            pass(&engine, &Canned(due("curator")), &dispatcher, at(time)).unwrap();
        }
        assert_eq!(dispatcher.calls.borrow().len(), 2);
    }

    #[test]
    fn two_due_kinds_dispatch_once_each_and_a_repeat_in_the_hour_adds_none() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let probe = Probe::Due(vec![
            DueItem {
                kind: "curator".into(),
                invoke: "a".into(),
            },
            DueItem {
                kind: "grooming".into(),
                invoke: "b".into(),
            },
        ]);
        pass(
            &engine,
            &Canned(probe.clone()),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        put_run(&engine, "run-1", &project, "done");
        put_run(&engine, "run-2", &project, "done");
        pass(
            &engine,
            &Canned(probe),
            &dispatcher,
            at("2026-11-22T10:40:00Z"),
        )
        .unwrap();
        assert_eq!(dispatcher.calls.borrow().len(), 2);
    }

    #[test]
    fn a_skipped_probe_dispatches_nothing_and_records_the_reason() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = pass(
            &engine,
            &Canned(Probe::Skipped("bee exited 2: boom".into())),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        assert!(dispatcher.calls.borrow().is_empty());
        assert_eq!(report.projects[0].outcome, "skipped");
        let ticks = engine.list_upkeep_ticks().unwrap();
        assert_eq!(ticks[0].outcome, "skipped");
        assert_eq!(ticks[0].detail, "bee exited 2: boom");
    }

    #[test]
    fn upkeep_false_in_the_project_file_skips_the_probe_and_the_dispatch() {
        let (engine, _project, dir) = engine();
        std::fs::write(dir.path().join(".waggledance.toml"), "upkeep = false\n").unwrap();
        let dispatcher = Recording::default();
        let report = pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        assert!(dispatcher.calls.borrow().is_empty());
        assert_eq!(report.projects[0].outcome, "opted-out");
    }

    #[test]
    fn orchestration_false_or_an_unreadable_file_skips_the_project() {
        for text in ["orchestration = false\n", "upkeep = tru\n"] {
            let (engine, _project, dir) = engine();
            std::fs::write(dir.path().join(".waggledance.toml"), text).unwrap();
            let dispatcher = Recording::default();
            let report = pass(
                &engine,
                &Canned(due("curator")),
                &dispatcher,
                at("2026-11-22T10:05:00Z"),
            )
            .unwrap();
            assert!(dispatcher.calls.borrow().is_empty(), "{text}");
            assert_eq!(report.projects[0].outcome, "opted-out", "{text}");
        }
    }

    #[test]
    fn an_invalid_kind_is_skipped_and_the_others_still_dispatch() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        let probe = Probe::Due(vec![
            DueItem {
                kind: "Bad_Kind".into(),
                invoke: "x".into(),
            },
            DueItem {
                kind: "curator".into(),
                invoke: "y".into(),
            },
        ]);
        let report = pass(
            &engine,
            &Canned(probe),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        assert_eq!(report.projects[0].kinds[0].result, KindOutcome::InvalidKind);
        assert_eq!(dispatcher.calls.borrow().len(), 1);
    }

    #[test]
    fn a_dispatch_error_is_reported_and_leaves_no_dispatch_row() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording {
            fail: true,
            ..Default::default()
        };
        let report = pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        assert_eq!(report.projects[0].outcome, "failed");
        assert!(engine.list_upkeep_dispatches().unwrap().is_empty());
    }

    #[test]
    fn no_bee_and_nothing_due_are_ticked_without_a_dispatch() {
        for (probe, outcome) in [(Probe::NoBee, "no-bee"), (Probe::NothingDue, "nothing-due")] {
            let (engine, _project, _dir) = engine();
            let dispatcher = Recording::default();
            let report = pass(
                &engine,
                &Canned(probe),
                &dispatcher,
                at("2026-11-22T10:05:00Z"),
            )
            .unwrap();
            assert!(dispatcher.calls.borrow().is_empty());
            assert_eq!(report.projects[0].outcome, outcome);
        }
    }

    #[test]
    fn status_names_the_last_tick_and_the_last_dispatch_per_kind() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(
            &engine,
            &Canned(due("curator")),
            &dispatcher,
            at("2026-11-22T10:05:00Z"),
        )
        .unwrap();
        put_run(&engine, "run-1", &project, "working");
        let status = status(&engine).unwrap();
        assert!(!status.enabled);
        assert_eq!(status.last_tick.as_deref(), Some("2026-11-22T10:05:00Z"));
        assert_eq!(status.projects[0].dispatches[0].run_status, "working");
        let text = status_lines(&status).join("\n");
        assert!(text.contains("upkeep: off"), "{text}");
        assert!(text.contains("last tick: 2026-11-22T10:05:00Z"), "{text}");
        assert!(text.contains("curator"), "{text}");
        assert!(text.contains("working"), "{text}");
    }

    #[test]
    fn the_loop_is_on_only_with_a_section_and_a_positive_interval() {
        let mut config = Config::default();
        assert!(!enabled(&config));
        config.upkeep = Some(UpkeepConfig::default());
        assert!(enabled(&config));
        assert_eq!(every(&config), Duration::from_secs(3600));
        config.upkeep = Some(UpkeepConfig {
            interval_minutes: 0,
            ..Default::default()
        });
        assert!(!enabled(&config));
    }

    fn schedule(hour: u8, minute: u8, offset: &str) -> DailySchedule {
        DailySchedule {
            hour,
            minute,
            offset: parse_offset(offset).unwrap(),
        }
    }

    #[test]
    fn next_daily_is_the_next_occurrence_strictly_after_now() {
        let vn = schedule(1, 0, "+07:00");
        for (now, next) in [
            ("2026-12-05T17:59:59Z", "2026-12-06T01:00:00+07:00"),
            ("2026-12-05T18:00:00Z", "2026-12-07T01:00:00+07:00"),
            ("2026-12-05T18:00:01Z", "2026-12-07T01:00:00+07:00"),
            ("2026-12-06T10:00:00Z", "2026-12-07T01:00:00+07:00"),
            ("2026-12-31T10:00:00Z", "2027-01-01T01:00:00+07:00"),
        ] {
            assert_eq!(next_daily(at(now), &vn), at(next), "{now}");
        }
        let west = schedule(23, 30, "-05:00");
        assert_eq!(
            next_daily(at("2026-12-06T04:29:00Z"), &west),
            at("2026-12-05T23:30:00-05:00")
        );
        let utc = schedule(0, 0, "+00:00");
        assert_eq!(
            next_daily(at("2026-12-06T00:00:00Z"), &utc),
            at("2026-12-07T00:00:00Z")
        );
    }

    #[test]
    fn upkeep_owned_paths_are_not_source_changes() {
        for path in [
            ".bee/state.json",
            "docs/knowledge/areas/a.md",
            ".claude/skills/x/SKILL.md",
            ".agents/skills/x/SKILL.md",
            ".opencode/skills/x/SKILL.md",
            ".claude/",
        ] {
            assert!(is_upkeep_path(path), "{path}");
        }
        for path in [
            "src/main.rs",
            "docs/usage.md",
            "docs/history/f/CONTEXT.md",
            ".claude/settings.json",
            "crates/x/.bee/y",
        ] {
            assert!(!is_upkeep_path(path), "{path}");
        }
    }

    #[test]
    fn status_entries_follow_renames_and_flag_deletions() {
        let raw = b" M src/a.rs\0R  new.rs\0old.rs\0 D gone.rs\0?? fresh/\0";
        assert_eq!(
            status_entries(raw),
            vec![
                ("src/a.rs".to_string(), false),
                ("new.rs".to_string(), false),
                ("gone.rs".to_string(), true),
                ("fresh/".to_string(), false),
            ]
        );
    }

    #[test]
    fn the_daily_schedule_parses_once_and_an_unparseable_value_turns_it_off() {
        let with = |at: Option<&str>, offset: Option<&str>| {
            daily(&Config {
                upkeep: Some(UpkeepConfig {
                    daily_at: at.map(str::to_string),
                    daily_utc_offset: offset.map(str::to_string),
                    ..Default::default()
                }),
                ..Default::default()
            })
        };
        assert_eq!(daily(&Config::default()), Daily::Off);
        assert_eq!(with(None, Some("+07:00")), Daily::Off);
        assert_eq!(
            with(Some("01:00"), None),
            Daily::On(schedule(1, 0, "+00:00"))
        );
        assert_eq!(
            with(Some("01:00"), Some("+07:00")),
            Daily::On(schedule(1, 0, "+07:00"))
        );
        for (at, offset) in [
            (Some("1:00"), None),
            (Some("24:00"), None),
            (Some("01:60"), None),
            (Some("0100"), None),
            (Some("01:00"), Some("07:00")),
            (Some("01:00"), Some("+7:00")),
            (Some("01:00"), Some("+99:00")),
        ] {
            assert!(
                matches!(with(at, offset), Daily::Invalid(_)),
                "{at:?} {offset:?}"
            );
        }
    }

    #[test]
    fn status_shows_the_daily_schedule_the_next_run_and_the_invalid_reason() {
        let mut config = Config::default();
        let now = at("2026-12-06T10:00:00Z");
        assert_eq!(daily_line(&daily_status(&config, now)), "daily: off");
        config.upkeep = Some(UpkeepConfig {
            daily_at: Some("01:00".into()),
            daily_utc_offset: Some("+07:00".into()),
            ..Default::default()
        });
        assert_eq!(
            daily_line(&daily_status(&config, now)),
            "daily: on at 01:00 +07:00, next 2026-12-06T18:00:00Z (2026-12-07T01:00:00+07:00)"
        );
        config.upkeep = Some(UpkeepConfig {
            daily_at: Some("soon".into()),
            ..Default::default()
        });
        let status = daily_status(&config, now);
        assert!(daily_line(&status).starts_with("daily: invalid "));
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["state"], "invalid");
    }

    struct Changed(Changes);

    impl ChangeProber for Changed {
        fn changes(&self, _root: &Path, _now: OffsetDateTime) -> Changes {
            self.0.clone()
        }
    }

    fn paths() -> Changes {
        Changes::Paths(vec!["src/a.rs".into(), "src/b.rs".into()])
    }

    fn daily_run(
        engine: &Engine,
        probe: Probe,
        changes: Changes,
        dispatcher: &Recording,
        now: &str,
        dry_run: bool,
    ) -> Report {
        daily_pass(
            engine,
            &Canned(probe),
            &Changed(changes),
            dispatcher,
            at(now),
            &schedule(1, 0, "+07:00"),
            dry_run,
        )
        .unwrap()
    }

    #[test]
    fn a_changed_project_is_dispatched_with_the_daily_request_id_and_task() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].2,
            format!("upkeep-{project}-knowledge-daily-20261206")
        );
        assert!(
            calls[0].1.starts_with("run the knowledge\n\n"),
            "{}",
            calls[0].1
        );
        assert!(calls[0].1.contains("2 source path(s)"), "{}", calls[0].1);
        assert!(calls[0].1.contains("src/a.rs, src/b.rs"), "{}", calls[0].1);
        assert!(
            calls[0].1.contains("2026-12-05T01:00:00+07:00"),
            "{}",
            calls[0].1
        );
        assert_eq!(report.projects[0].outcome, "dispatched");
        let ticks = engine.list_upkeep_ticks().unwrap();
        assert_eq!(ticks[0].outcome, "dispatched");
        assert_eq!(ticks[0].detail, "daily: knowledge");
    }

    #[test]
    fn more_than_five_changed_paths_name_five_and_count_the_rest() {
        let many: Vec<String> = (0..8).map(|i| format!("f{i}.rs")).collect();
        let task = daily_task("go", &many, "then");
        assert!(task.contains("8 source path(s)"), "{task}");
        assert!(task.contains("f4.rs and 3 more"), "{task}");
        assert!(!task.contains("f5.rs"), "{task}");
    }

    #[test]
    fn a_second_pass_the_same_local_day_dispatches_nothing() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        put_run(&engine, "run-1", &project, "done");
        let again = daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-06T10:00:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(again.projects[0].outcome, "running");
        daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-06T18:00:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
    }

    #[test]
    fn a_daily_run_over_an_open_hourly_dispatch_waits() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(
            &engine,
            &Canned(due("knowledge")),
            &dispatcher,
            at("2026-12-05T17:05:00Z"),
        )
        .unwrap();
        put_run(&engine, "run-1", &project, "working");
        let report = daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(report.projects[0].outcome, "running");
    }

    #[test]
    fn an_unchanged_project_is_never_probed_or_dispatched() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = daily_run(
            &engine,
            Probe::Skipped("must not be asked".into()),
            Changes::Paths(Vec::new()),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        assert!(dispatcher.calls.borrow().is_empty());
        assert_eq!(report.projects[0].outcome, "unchanged");
        assert_eq!(engine.list_upkeep_ticks().unwrap()[0].detail, "daily: ");
    }

    #[test]
    fn daily_outcomes_name_why_a_project_was_skipped_or_has_no_bee() {
        let cases = [
            (
                Probe::NothingDue,
                Changes::NotGit,
                "skipped",
                "not a git repository",
            ),
            (
                Probe::NothingDue,
                Changes::Error("boom".into()),
                "skipped",
                "git error: boom",
            ),
            (
                Probe::Skipped("bee exited 2: x".into()),
                paths(),
                "skipped",
                "bee error: bee exited 2: x",
            ),
            (
                Probe::NothingDue,
                paths(),
                "skipped",
                "no upkeep kind present",
            ),
            (Probe::NoBee, paths(), "no-bee", ""),
        ];
        for (probe, changes, outcome, detail) in cases {
            let (engine, _project, _dir) = engine();
            let dispatcher = Recording::default();
            let report = daily_run(
                &engine,
                probe,
                changes,
                &dispatcher,
                "2026-12-05T18:00:00Z",
                false,
            );
            assert!(dispatcher.calls.borrow().is_empty());
            assert_eq!(report.projects[0].outcome, outcome);
            assert_eq!(report.projects[0].detail, detail);
        }
    }

    #[test]
    fn the_daily_pass_dispatches_only_knowledge_and_verify_and_names_the_rest() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        let item = |kind: &str| DueItem {
            kind: kind.into(),
            invoke: format!("run the {kind}"),
        };
        let report = daily_run(
            &engine,
            Probe::Due(vec![item("knowledge"), item("verify"), item("fix-at")]),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
        assert!(dispatcher
            .calls
            .borrow()
            .iter()
            .all(|call| !call.1.contains("fix-at")));
        assert_eq!(report.projects[0].outcome, "dispatched");
        assert_eq!(
            report.projects[0].detail,
            "knowledge, verify; not run daily: fix-at"
        );
        let without_verify = daily_run(
            &engine,
            Probe::Due(vec![item("knowledge"), item("fix-at")]),
            paths(),
            &Recording::default(),
            "2026-12-06T18:00:00Z",
            true,
        );
        assert_eq!(without_verify.projects[0].outcome, "would-dispatch");
        assert_eq!(
            without_verify.projects[0].detail,
            "knowledge; not run daily: fix-at"
        );
        let only_other = daily_run(
            &engine,
            Probe::Due(vec![item("fix-at")]),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
        assert_eq!(only_other.projects[0].outcome, "skipped");
        assert_eq!(
            only_other.projects[0].detail,
            "no knowledge or verify upkeep present; not run daily: fix-at"
        );
    }

    #[test]
    fn a_project_with_only_fix_at_present_dispatches_nothing_live_or_dry() {
        for dry_run in [false, true] {
            let (engine, _project, _dir) = engine();
            let dispatcher = Recording::default();
            let report = daily_run(
                &engine,
                due("fix-at"),
                paths(),
                &dispatcher,
                "2026-12-05T18:00:00Z",
                dry_run,
            );
            assert!(dispatcher.calls.borrow().is_empty());
            assert!(engine.list_upkeep_dispatches().unwrap().is_empty());
            let project = &report.projects[0];
            assert_eq!(project.outcome, "skipped");
            assert!(project.kinds.is_empty());
            assert!(
                project.detail.contains("not run daily: fix-at"),
                "{}",
                project.detail
            );
            if !dry_run {
                let ticks = engine.list_upkeep_ticks().unwrap();
                assert_eq!(ticks[0].outcome, "skipped");
                assert!(ticks[0].detail.contains("fix-at"), "{}", ticks[0].detail);
            }
        }
    }

    #[test]
    fn an_opted_out_project_is_not_looked_at_in_the_daily_pass() {
        let (engine, _project, dir) = engine();
        std::fs::write(dir.path().join(".waggledance.toml"), "upkeep = false\n").unwrap();
        let dispatcher = Recording::default();
        let report = daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            false,
        );
        assert!(dispatcher.calls.borrow().is_empty());
        assert_eq!(report.projects[0].outcome, "opted-out");
    }

    #[test]
    fn a_dry_run_dispatches_nothing_and_writes_no_record() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = daily_run(
            &engine,
            due("knowledge"),
            paths(),
            &dispatcher,
            "2026-12-05T18:00:00Z",
            true,
        );
        assert!(dispatcher.calls.borrow().is_empty());
        assert!(engine.list_upkeep_dispatches().unwrap().is_empty());
        assert!(engine.list_upkeep_ticks().unwrap().is_empty());
        assert_eq!(report.projects[0].outcome, "would-dispatch");
        assert_eq!(
            report.projects[0].kinds[0].result,
            KindOutcome::WouldDispatch {
                request_id: format!("upkeep-{project}-knowledge-daily-20261206")
            }
        );
    }

    #[test]
    fn the_summary_lists_what_happened_and_stays_silent_when_nothing_did() {
        let row = |project: &str, outcome: &str, detail: &str| ProjectReport {
            project: project.into(),
            outcome: outcome.into(),
            detail: detail.into(),
            kinds: Vec::new(),
        };
        let quiet = Report {
            projects: vec![row("a", "unchanged", ""), row("b", "opted-out", "off")],
        };
        let (line, message) = daily_summary(&quiet);
        assert_eq!(line, "daily upkeep: 2 projects, 1 unchanged, 1 opted-out");
        assert_eq!(message, None);
        let busy = Report {
            projects: vec![
                row("a", "unchanged", ""),
                row("b", "dispatched", "knowledge, verify"),
                row("c", "failed", "paseo is down"),
                row("d", "skipped", "not a git repository"),
                row("e", "no-bee", ""),
            ],
        };
        let (_, message) = daily_summary(&busy);
        let message = message.unwrap();
        for part in [
            "1 dispatched",
            "1 unchanged",
            "dispatched: b (knowledge, verify)",
            "failed: c (paseo is down)",
            "skipped: d (not a git repository)",
            "no-bee: e",
        ] {
            assert!(message.contains(part), "{part} in {message}");
        }
        assert!(!message.contains("\nunchanged"), "{message}");
    }

    fn both_kinds() -> Probe {
        Probe::Due(vec![
            DueItem {
                kind: "knowledge".into(),
                invoke: "/bee-knowledge-upkeep".into(),
            },
            DueItem {
                kind: "verify".into(),
                invoke: "/bee-verify-upkeep".into(),
            },
        ])
    }

    #[test]
    fn each_present_kind_dispatches_once_under_the_local_day_of_a_plus_seven_offset() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = daily_run(
            &engine,
            both_kinds(),
            paths(),
            &dispatcher,
            "2026-12-05T18:30:00Z",
            false,
        );
        let ids: Vec<String> = dispatcher
            .calls
            .borrow()
            .iter()
            .map(|c| c.2.clone())
            .collect();
        assert_eq!(
            ids,
            vec![
                format!("upkeep-{project}-knowledge-daily-20261206"),
                format!("upkeep-{project}-verify-daily-20261206"),
            ]
        );
        assert_eq!(report.projects[0].outcome, "dispatched");
        assert_eq!(engine.list_upkeep_dispatches().unwrap().len(), 2);
    }

    #[test]
    fn a_later_pass_the_same_local_day_with_both_runs_finished_dispatches_nothing() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        daily_run(
            &engine,
            both_kinds(),
            paths(),
            &dispatcher,
            "2026-12-05T18:30:00Z",
            false,
        );
        put_run(&engine, "run-1", &project, "done");
        put_run(&engine, "run-2", &project, "done");
        let again = daily_run(
            &engine,
            both_kinds(),
            paths(),
            &dispatcher,
            "2026-12-06T16:59:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
        assert!(again.projects[0]
            .kinds
            .iter()
            .all(|k| matches!(k.result, KindOutcome::SameWindow { .. })));
    }

    #[test]
    fn an_unchanged_project_sits_beside_a_changed_one_without_a_dispatch() {
        let (engine, changed, _dir) = engine();
        let quiet_dir = tempfile::tempdir().unwrap();
        let quiet = engine.register(quiet_dir.path(), Some("quiet")).unwrap();
        struct Only(std::path::PathBuf);
        impl ChangeProber for Only {
            fn changes(&self, root: &Path, _now: OffsetDateTime) -> Changes {
                if root == self.0 {
                    paths()
                } else {
                    Changes::Paths(Vec::new())
                }
            }
        }
        let changed_root = engine
            .list_projects()
            .unwrap()
            .into_iter()
            .find(|p| p.id == changed)
            .unwrap()
            .root_path;
        let dispatcher = Recording::default();
        let report = daily_pass(
            &engine,
            &Canned(due("knowledge")),
            &Only(changed_root),
            &dispatcher,
            at("2026-12-05T18:30:00Z"),
            &schedule(1, 0, "+07:00"),
            false,
        )
        .unwrap();
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, changed);
        let outcome = |id: &str| {
            report
                .projects
                .iter()
                .find(|p| p.project == id)
                .unwrap()
                .outcome
                .clone()
        };
        assert_eq!(outcome(&changed), "dispatched");
        assert_eq!(outcome(&quiet.id), "unchanged");
    }

    #[test]
    fn a_dry_run_of_both_kinds_leaves_the_next_real_pass_free_to_dispatch() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        let dry = daily_run(
            &engine,
            both_kinds(),
            paths(),
            &dispatcher,
            "2026-12-05T18:30:00Z",
            true,
        );
        assert_eq!(dry.projects[0].outcome, "would-dispatch");
        assert!(dispatcher.calls.borrow().is_empty());
        assert!(engine.list_upkeep_ticks().unwrap().is_empty());
        assert!(engine.list_upkeep_dispatches().unwrap().is_empty());
        daily_run(
            &engine,
            both_kinds(),
            paths(),
            &dispatcher,
            "2026-12-05T18:30:00Z",
            false,
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
    }

    #[test]
    fn one_in_the_morning_at_plus_seven_is_eighteen_hundred_utc() {
        let vn = schedule(1, 0, "+07:00");
        assert_eq!(
            next_daily(at("2026-12-06T10:00:00Z"), &vn),
            at("2026-12-06T18:00:00Z")
        );
        assert_eq!(
            next_daily(at("2026-12-06T18:00:00Z"), &vn),
            at("2026-12-07T18:00:00Z")
        );
    }

    #[cfg(unix)]
    mod real_git {
        use super::*;

        fn git_ok(root: &Path, args: &[&str]) {
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t.test"])
                .args(args)
                .current_dir(root)
                .output()
                .unwrap();
            assert!(out.status.success(), "{args:?}: {:?}", out);
        }

        fn write(root: &Path, rel: &str, text: &str) {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        #[test]
        fn only_source_changes_in_the_window_count_and_upkeep_output_never_does() {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            assert_eq!(
                GitChangeProber.changes(root, OffsetDateTime::now_utc()),
                Changes::NotGit
            );
            git_ok(root, &["init", "-q"]);
            assert_eq!(
                GitChangeProber.changes(root, OffsetDateTime::now_utc()),
                Changes::Paths(Vec::new())
            );
            write(root, "src/a.rs", "1");
            write(root, "docs/knowledge/areas/k.md", "1");
            write(root, ".bee/state.json", "1");
            git_ok(root, &["add", "-A"]);
            git_ok(root, &["commit", "-q", "-m", "first"]);
            let now = OffsetDateTime::now_utc();
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(vec!["src/a.rs".into()])
            );
            assert_eq!(
                GitChangeProber.changes(root, now + time::Duration::hours(30)),
                Changes::Paths(Vec::new())
            );
            write(root, "docs/knowledge/areas/k.md", "2");
            write(root, ".claude/skills/x/SKILL.md", "2");
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(vec!["src/a.rs".into()])
            );
            write(root, "src/new.rs", "2");
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(vec!["src/a.rs".into(), "src/new.rs".into()])
            );
            assert_eq!(
                GitChangeProber.changes(root, now + time::Duration::hours(30)),
                Changes::Paths(Vec::new())
            );
        }

        fn present_kinds_past_a_busy_script(root: &Path) -> Probe {
            let mut probe = BeeProber.present_kinds(root);
            for _ in 0..50 {
                match &probe {
                    Probe::Skipped(why) if why.contains("Text file busy") => {
                        std::thread::sleep(Duration::from_millis(20));
                        probe = BeeProber.present_kinds(root);
                    }
                    _ => break,
                }
            }
            probe
        }

        #[test]
        fn present_kinds_come_from_both_exit_codes_whatever_is_due() {
            let dir = tempfile::tempdir().unwrap();
            let body = |exit: i32| {
                format!(
                    "echo '{{\"items\":[{{\"kind\":\"knowledge\",\"invoke\":\"/k\",\"present\":true,\"due\":false}},{{\"kind\":\"verify\",\"invoke\":\"\",\"present\":true}},{{\"kind\":\"other\",\"invoke\":\"/o\",\"present\":false,\"due\":true}}]}}'; exit {exit}"
                )
            };
            for exit in [0, 10] {
                super::real_script::bee_script(dir.path(), &body(exit));
                assert_eq!(
                    present_kinds_past_a_busy_script(dir.path()),
                    Probe::Due(vec![DueItem {
                        kind: "knowledge".into(),
                        invoke: "/k".into()
                    }])
                );
            }
            super::real_script::bee_script(dir.path(), "exit 3");
            assert!(matches!(
                present_kinds_past_a_busy_script(dir.path()),
                Probe::Skipped(_)
            ));
        }

        fn age(root: &Path, rel: &str, hours: u64) {
            let file = std::fs::File::options()
                .write(true)
                .open(root.join(rel))
                .unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600))
                .unwrap();
        }

        fn repo_with_an_old_commit() -> tempfile::TempDir {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            git_ok(root, &["init", "-q"]);
            write(root, "src/old.rs", "1");
            git_ok(root, &["add", "-A"]);
            let old = "2026-01-01T00:00:00Z";
            let out = std::process::Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t.test"])
                .args(["commit", "-q", "-m", "old", "--date", old])
                .env("GIT_COMMITTER_DATE", old)
                .current_dir(root)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            age(root, "src/old.rs", 48);
            dir
        }

        #[test]
        fn a_recent_commit_counts_and_one_older_than_a_day_does_not() {
            let dir = repo_with_an_old_commit();
            let root = dir.path();
            let now = OffsetDateTime::now_utc();
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(Vec::new())
            );
            write(root, "src/fresh.rs", "1");
            git_ok(root, &["add", "-A"]);
            git_ok(root, &["commit", "-q", "-m", "fresh"]);
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(vec!["src/fresh.rs".into()])
            );
        }

        #[test]
        fn a_commit_touching_only_bee_and_knowledge_paths_is_no_change() {
            let dir = repo_with_an_old_commit();
            let root = dir.path();
            write(root, ".bee/state.json", "1");
            write(root, "docs/knowledge/areas/k.md", "1");
            git_ok(root, &["add", "-A"]);
            git_ok(root, &["commit", "-q", "-m", "upkeep"]);
            assert_eq!(
                GitChangeProber.changes(root, OffsetDateTime::now_utc()),
                Changes::Paths(Vec::new())
            );
        }

        #[test]
        fn an_uncommitted_edit_counts_only_while_its_mtime_is_inside_the_day() {
            let dir = repo_with_an_old_commit();
            let root = dir.path();
            write(root, "src/old.rs", "2");
            write(root, "src/untracked.rs", "1");
            let now = OffsetDateTime::now_utc();
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(vec!["src/old.rs".into(), "src/untracked.rs".into()])
            );
            age(root, "src/old.rs", 25);
            age(root, "src/untracked.rs", 48);
            assert_eq!(
                GitChangeProber.changes(root, now),
                Changes::Paths(Vec::new())
            );
        }

        #[test]
        fn a_plain_directory_is_not_git() {
            let dir = tempfile::tempdir().unwrap();
            write(dir.path(), "src/a.rs", "1");
            assert_eq!(
                GitChangeProber.changes(dir.path(), OffsetDateTime::now_utc()),
                Changes::NotGit
            );
        }
    }

    #[cfg(unix)]
    mod real_script {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        pub(super) fn bee_script(root: &Path, body: &str) {
            let dir = root.join(".bee").join("bin");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("bee");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        #[test]
        fn exit_10_with_a_due_item_parses_and_other_exits_skip() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(BeeProber.probe(dir.path()), Probe::NoBee);
            bee_script(
                dir.path(),
                "echo '{\"schema\":\"bee-upkeep-due/v1\",\"extra\":1,\"items\":[{\"kind\":\"knowledge\",\"invoke\":\"go\",\"due\":true,\"more\":1},{\"kind\":\"x\",\"invoke\":\"n\",\"due\":false}]}'; exit 10",
            );
            assert_eq!(
                BeeProber.probe(dir.path()),
                Probe::Due(vec![DueItem {
                    kind: "knowledge".into(),
                    invoke: "go".into()
                }])
            );
            bee_script(dir.path(), "echo oops >&2; exit 3");
            match BeeProber.probe(dir.path()) {
                Probe::Skipped(why) => assert!(why.contains("exited 3"), "{why}"),
                other => panic!("{other:?}"),
            }
            bee_script(dir.path(), "echo not-json; exit 10");
            assert!(matches!(BeeProber.probe(dir.path()), Probe::Skipped(_)));
            bee_script(dir.path(), "exit 0");
            assert_eq!(BeeProber.probe(dir.path()), Probe::NothingDue);
        }

        #[test]
        fn a_pass_over_real_scripts_maps_each_exit_to_its_outcome() {
            let cases: [(&str, &str, bool); 5] = [
                ("exit 0", "nothing-due", false),
                ("exit 1", "skipped", false),
                ("exit 2", "skipped", false),
                ("echo garbage; exit 10", "skipped", false),
                (
                    "echo '{\"items\":[{\"kind\":\"knowledge\",\"invoke\":\"go\",\"due\":true}]}'; exit 10",
                    "dispatched",
                    true,
                ),
            ];
            for (body, outcome, dispatches) in cases {
                let (engine, _project, dir) = engine();
                bee_script(dir.path(), body);
                let dispatcher = Recording::default();
                let report =
                    pass(&engine, &BeeProber, &dispatcher, at("2026-11-22T10:05:00Z")).unwrap();
                assert_eq!(report.projects[0].outcome, outcome, "{body}");
                assert_eq!(!dispatcher.calls.borrow().is_empty(), dispatches, "{body}");
                assert_eq!(engine.list_upkeep_ticks().unwrap()[0].outcome, outcome);
            }
        }

        #[test]
        fn upkeep_false_never_runs_the_script() {
            let (engine, _project, dir) = engine();
            let marker = dir.path().join("probed");
            bee_script(dir.path(), &format!("touch {}; exit 0", marker.display()));
            std::fs::write(dir.path().join(".waggledance.toml"), "upkeep = false\n").unwrap();
            let dispatcher = Recording::default();
            let report =
                pass(&engine, &BeeProber, &dispatcher, at("2026-11-22T10:05:00Z")).unwrap();
            assert_eq!(report.projects[0].outcome, "opted-out");
            assert!(!marker.exists());
            assert!(dispatcher.calls.borrow().is_empty());
        }

        #[test]
        fn a_project_without_a_bee_script_is_no_bee() {
            let (engine, _project, _dir) = engine();
            let dispatcher = Recording::default();
            let report =
                pass(&engine, &BeeProber, &dispatcher, at("2026-11-22T10:05:00Z")).unwrap();
            assert_eq!(report.projects[0].outcome, "no-bee");
        }
    }
}

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::time::{interval_at, MissedTickBehavior};
use waggledance_core::config::UpkeepConfig;
use waggledance_core::domain::{Project, UpkeepDispatch, UpkeepTick};
use waggledance_core::process::{run_with_deadline, RunError};
use waggledance_core::{project_settings, Config, Engine};

use crate::intake::{Dispatcher, McpDispatcher};

const FIRST_PASS_AFTER: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_CAP: usize = 1024 * 1024;
const DUE_EXIT: i32 = 10;
const REASON_CHARS: usize = 200;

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
}

pub struct BeeProber;

impl Prober for BeeProber {
    fn probe(&self, root: &Path) -> Probe {
        let bee = root.join(".bee").join("bin").join("bee");
        if !bee.is_file() {
            return Probe::NoBee;
        }
        let mut cmd = std::process::Command::new(&bee);
        cmd.args(["upkeep", "due", "--json"]).current_dir(root);
        let out = match run_with_deadline(&mut cmd, None, PROBE_TIMEOUT, PROBE_CAP) {
            Ok(out) => out,
            Err(RunError::Spawn(e)) => return Probe::Skipped(format!("could not run bee: {e}")),
            Err(RunError::Timeout(secs)) => {
                return Probe::Skipped(format!("bee timed out after {secs} s"))
            }
        };
        match out.code {
            Some(0) => Probe::NothingDue,
            Some(DUE_EXIT) => match serde_json::from_slice::<DueDoc>(&out.stdout) {
                Ok(doc) => {
                    let items: Vec<DueItem> = doc
                        .items
                        .into_iter()
                        .filter(|i| i.due && !i.invoke.trim().is_empty())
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
            },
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

fn opt_out(root: &Path) -> Option<String> {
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

fn dispatch_kind(
    engine: &Engine,
    dispatcher: &dyn Dispatcher,
    project: &str,
    item: &DueItem,
    window: &str,
    at: &str,
    previous: Option<&UpkeepDispatch>,
) -> KindOutcome {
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
    match dispatcher.dispatch(project, &item.invoke, &request_id) {
        Ok(run_id) => {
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
    window: &str,
    at: &str,
    dispatches: &[UpkeepDispatch],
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
            let kinds: Vec<KindReport> = items
                .iter()
                .map(|item| KindReport {
                    kind: item.kind.clone(),
                    result: dispatch_kind(
                        engine,
                        dispatcher,
                        &project.id,
                        item,
                        window,
                        at,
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

pub fn pass(
    engine: &Engine,
    prober: &dyn Prober,
    dispatcher: &dyn Dispatcher,
    now: OffsetDateTime,
) -> Result<Report> {
    let at = now.format(&Rfc3339)?;
    let window = window(now);
    let mut report = Report::default();
    for project in engine.list_projects()? {
        let dispatches = engine.list_upkeep_dispatches().unwrap_or_default();
        let done = tick_project(
            engine,
            prober,
            dispatcher,
            &project,
            &window,
            &at,
            &dispatches,
        );
        let recorded = engine.upsert_upkeep_tick(&UpkeepTick {
            project_id: project.id.clone(),
            ticked_at: at.clone(),
            outcome: done.outcome.clone(),
            detail: done.detail.clone(),
        });
        if let Err(e) = recorded {
            tracing::warn!("upkeep: {} tick not recorded: {e}", project.id);
        }
        report.projects.push(done);
    }
    Ok(report)
}

pub fn run_pass(engine: &Engine) -> Result<Report> {
    pass(
        engine,
        &BeeProber,
        &McpDispatcher { engine },
        OffsetDateTime::now_utc(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub enabled: bool,
    pub interval_minutes: Option<u64>,
    pub last_tick: Option<String>,
    pub projects: Vec<ProjectView>,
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
        last_tick: ticks.iter().map(|t| t.ticked_at.clone()).max(),
        projects,
    })
}

pub fn status_lines(status: &Status) -> Vec<String> {
    let mut lines = vec![match status.interval_minutes {
        Some(m) => format!("upkeep: on, every {m} min"),
        None => "upkeep: off".to_string(),
    }];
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
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use std::cell::RefCell;
    use waggledance_core::domain::Run;
    use waggledance_core::SqliteStore;

    struct Canned(Probe);

    impl Prober for Canned {
        fn probe(&self, _root: &Path) -> Probe {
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
        });
        assert!(!enabled(&config));
    }

    #[cfg(unix)]
    mod real_script {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn bee_script(root: &Path, body: &str) {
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
                "echo '{\"schema\":\"bee-upkeep-due/v1\",\"extra\":1,\"items\":[{\"kind\":\"curator\",\"invoke\":\"go\",\"due\":true,\"more\":1},{\"kind\":\"x\",\"invoke\":\"n\",\"due\":false}]}'; exit 10",
            );
            assert_eq!(
                BeeProber.probe(dir.path()),
                Probe::Due(vec![DueItem {
                    kind: "curator".into(),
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
                    "echo '{\"items\":[{\"kind\":\"curator\",\"invoke\":\"go\",\"due\":true}]}'; exit 10",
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

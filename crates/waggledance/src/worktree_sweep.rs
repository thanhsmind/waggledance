use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;
use time::format_description::well_known::Rfc3339;
use time::{Date, Month, OffsetDateTime};
use waggledance_core::domain::{Project, UpkeepDispatch};
use waggledance_core::worktree_ledger::{Verdict, WorktreeRow};
use waggledance_core::worktree_sweep::{activity, Activity};
use waggledance_core::Engine;

use crate::intake::{Dispatcher, McpDispatcher};
use crate::upkeep::{
    configured_offset, dispatch_kind, opt_out, record_tick, DueItem, KindReport, ProjectReport,
    Report, Stamp,
};

pub const KIND: &str = "worktree-sweep";
const SKILL: &str = include_str!("../../../docs/worktree-sweep-skill.md");
const NAMED_PATHS: usize = 5;

pub trait SweepProber {
    fn activity(&self, root: &Path, since: OffsetDateTime) -> Activity;
}

pub struct GitSweepProber;

impl SweepProber for GitSweepProber {
    fn activity(&self, root: &Path, since: OffsetDateTime) -> Activity {
        activity(root, since)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SweepOptions {
    pub dry_run: bool,
    pub since_hours: Option<u64>,
    pub projects: Vec<String>,
    pub day: Option<String>,
    pub report: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportRow {
    pub project: String,
    pub request_id: String,
    pub run_id: String,
    pub status: String,
    pub updated_at: String,
    pub result: Option<Value>,
    pub note: Option<String>,
}

pub fn parse_day(text: &str) -> Result<String> {
    let bad = || anyhow!("day must be YYYY-MM-DD, got {text:?}");
    let parts: Vec<&str> = text.split('-').collect();
    let [y, m, d] = parts[..] else {
        return Err(bad());
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return Err(bad());
    }
    let year: i32 = y.parse().map_err(|_| bad())?;
    let month: u8 = m.parse().map_err(|_| bad())?;
    let day: u8 = d.parse().map_err(|_| bad())?;
    let month = Month::try_from(month).map_err(|_| bad())?;
    Date::from_calendar_date(year, month, day).map_err(|_| bad())?;
    Ok(text.to_string())
}

fn request_id(project: &str, day: &str) -> String {
    format!("upkeep-{project}-{KIND}-{day}")
}

fn task(
    project: &str,
    day: &str,
    since: &str,
    older_than_days: u64,
    paths: &[String],
    linked: usize,
    kept: &str,
) -> String {
    let named = paths
        .iter()
        .take(NAMED_PATHS)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Project: {project}\nDay: {day}\nSince: {since}\nRequest id: {}\nOlder than days: {older_than_days}\nMode: dry-run list only\nSelected because: {} path(s) active across {linked} linked worktree(s) ({named})\nKeep these worktrees: {kept}\n\nEnd with the single json block the skill defines.\n\n{SKILL}",
        request_id(project, day),
        paths.len()
    )
}

fn kept_line(engine: &Engine, project: &Project) -> String {
    match crate::ownership::worktree_rows(engine, &project.id, &project.root_path) {
        Ok(rows) => {
            let kept: Vec<String> = rows
                .iter()
                .filter(|r| r.kept())
                .map(|r| format!("{} ({})", r.path.display(), r.reason))
                .collect();
            match kept.is_empty() {
                true => "none named by waggledance".into(),
                false => kept.join("; "),
            }
        }
        Err(why) => format!("all of them, because their owners could not be read: {why}"),
    }
}

fn recheck(doc: &mut Value, rows: &Result<Vec<WorktreeRow>, String>) {
    let Some(listed) = doc.get_mut("worktrees").and_then(Value::as_array_mut) else {
        return;
    };
    let mut changed = 0u64;
    for entry in listed.iter_mut().filter(|e| e["verdict"] == "propose") {
        let why = match rows {
            Err(why) => Some(("owner-unknown", why.clone())),
            Ok(rows) => rows
                .iter()
                .find(|r| {
                    entry["path"]
                        .as_str()
                        .is_some_and(|p| Path::new(p) == r.path)
                })
                .and_then(|r| match r.verdict {
                    Verdict::InFlight => Some(("live-owner", r.reason.clone())),
                    Verdict::Unknown => Some(("owner-unknown", r.reason.clone())),
                    _ if r.dirty => Some(("dirty", r.reason.clone())),
                    _ => None,
                }),
        };
        if let Some((code, detail)) = why {
            entry["verdict"] = json!("keep");
            entry["reasons"] = json!([code]);
            entry["recheck"] = json!(detail);
            changed += 1;
        }
    }
    if changed == 0 {
        return;
    }
    if let Some(counts) = doc.get_mut("counts") {
        let at = |key: &str| counts.get(key).and_then(Value::as_u64).unwrap_or(0);
        let (keep, propose) = (at("keep") + changed, at("propose").saturating_sub(changed));
        counts["keep"] = json!(keep);
        counts["propose"] = json!(propose);
    }
}

pub fn today(engine: &Engine, now: OffsetDateTime) -> Result<String> {
    let offset = configured_offset(&engine.config).map_err(|why| anyhow!(why))?;
    let local = now.to_offset(offset);
    Ok(format!(
        "{:04}-{:02}-{:02}",
        local.year(),
        u8::from(local.month()),
        local.day()
    ))
}

struct Pass<'a> {
    engine: &'a Engine,
    changes: &'a dyn SweepProber,
    dispatcher: &'a dyn Dispatcher,
    at: String,
    since: OffsetDateTime,
    since_text: String,
    day: &'a str,
    older_than_days: u64,
    dry_run: bool,
}

fn project_report(
    project: &str,
    outcome: &str,
    detail: String,
    kinds: Vec<KindReport>,
) -> ProjectReport {
    ProjectReport {
        project: project.to_string(),
        outcome: outcome.into(),
        detail,
        kinds,
    }
}

fn sweep_project(pass: &Pass, project: &Project, dispatches: &[UpkeepDispatch]) -> ProjectReport {
    let report = |outcome: &str, detail: String, kinds: Vec<KindReport>| {
        project_report(&project.id, outcome, detail, kinds)
    };
    if let Some(why) = opt_out(&project.root_path) {
        return report("opted-out", why, Vec::new());
    }
    let (linked, paths) = match pass.changes.activity(&project.root_path, pass.since) {
        Activity::NotGit => return report("not-git", String::new(), Vec::new()),
        Activity::NoWorktrees => return report("no-worktrees", String::new(), Vec::new()),
        Activity::Inactive => return report("inactive", String::new(), Vec::new()),
        Activity::Error(why) => return report("skipped", format!("git error: {why}"), Vec::new()),
        Activity::Selected {
            linked_worktrees,
            paths,
        } => (linked_worktrees, paths),
    };
    let item = DueItem {
        kind: KIND.into(),
        invoke: task(
            &project.id,
            pass.day,
            &pass.since_text,
            pass.older_than_days,
            &paths,
            linked,
            &kept_line(pass.engine, project),
        ),
    };
    let result = dispatch_kind(
        pass.engine,
        pass.dispatcher,
        &project.id,
        &item,
        &Stamp {
            window: pass.day,
            at: &pass.at,
            dry_run: pass.dry_run,
            gate: None,
        },
        dispatches
            .iter()
            .find(|d| d.project_id == project.id && d.kind == KIND),
    );
    report(
        "selected",
        format!(
            "{linked} linked worktree(s), {} active path(s)",
            paths.len()
        ),
        vec![KindReport {
            kind: KIND.into(),
            result,
        }],
    )
}

#[allow(clippy::too_many_arguments)]
pub fn sweep_pass(
    engine: &Engine,
    changes: &dyn SweepProber,
    dispatcher: &dyn Dispatcher,
    now: OffsetDateTime,
    day: &str,
    since_hours: u64,
    only: &[String],
    dry_run: bool,
) -> Result<Report> {
    let since = now - time::Duration::hours(i64::try_from(since_hours).unwrap_or(i64::MAX / 3600));
    let pass = Pass {
        engine,
        changes,
        dispatcher,
        at: now.format(&Rfc3339)?,
        since,
        since_text: since.format(&Rfc3339)?,
        day,
        older_than_days: engine.config.worktree_sweep.older_than_days,
        dry_run,
    };
    let projects = engine.list_projects()?;
    let mut report = Report::default();
    for id in only {
        if !projects.iter().any(|p| &p.id == id) {
            report.projects.push(project_report(
                id,
                "unknown-project",
                "not a registered project".into(),
                Vec::new(),
            ));
        }
    }
    for project in projects
        .iter()
        .filter(|p| only.is_empty() || only.contains(&p.id))
    {
        let dispatches = engine.list_upkeep_dispatches().unwrap_or_default();
        let done = sweep_project(&pass, project, &dispatches);
        if !dry_run {
            record_tick(
                engine,
                &project.id,
                &pass.at,
                &done.outcome,
                &format!("worktree-sweep: {}", done.detail),
            );
        }
        report.projects.push(done);
    }
    Ok(report)
}

fn last_json_block(transcript: &str) -> Option<&str> {
    let start = transcript.rfind("```json")? + "```json".len();
    let rest = &transcript[start..];
    let end = rest.find("```")?;
    Some(rest[..end].trim())
}

fn read_result(engine: &Engine, run_id: &str) -> (Option<Value>, Option<String>) {
    let Some(transcript) = engine.run_final_transcript(run_id).ok().flatten() else {
        return (None, Some("no-report-yet".into()));
    };
    let Some(block) = last_json_block(&transcript) else {
        return (None, Some("no-report-yet".into()));
    };
    match serde_json::from_str::<Value>(block) {
        Ok(doc) if doc.get("skill").and_then(Value::as_str) == Some(KIND) => (Some(doc), None),
        _ => (None, Some("unparsable-report".into())),
    }
}

pub fn sweep_report(engine: &Engine, day: &str, only: &[String]) -> Result<Vec<ReportRow>> {
    let suffix = format!("-{day}");
    let mut rows = Vec::new();
    for d in engine.list_upkeep_dispatches()? {
        if d.kind != KIND
            || !d.request_id.ends_with(&suffix)
            || !(only.is_empty() || only.contains(&d.project_id))
        {
            continue;
        }
        let run = engine.get_run(&d.run_id)?;
        let (mut result, note) = read_result(engine, &d.run_id);
        if let Some(doc) = &mut result {
            let rows = match engine.get_project(&d.project_id)? {
                Some(p) => crate::ownership::worktree_rows(engine, &p.id, &p.root_path),
                None => Err("the project is no longer registered".into()),
            };
            recheck(doc, &rows);
        }
        rows.push(ReportRow {
            project: d.project_id,
            request_id: d.request_id,
            run_id: d.run_id,
            status: run
                .as_ref()
                .map_or_else(|| "missing".into(), |r| r.status.clone()),
            updated_at: run.map(|r| r.updated_at).unwrap_or_default(),
            result,
            note,
        });
    }
    rows.sort_by(|a, b| a.project.cmp(&b.project));
    Ok(rows)
}

pub fn run(engine: &Engine, opts: &SweepOptions) -> Result<Value> {
    run_at(engine, opts, OffsetDateTime::now_utc())
}

fn run_at(engine: &Engine, opts: &SweepOptions, now: OffsetDateTime) -> Result<Value> {
    if opts.report && (opts.dry_run || opts.since_hours.is_some()) {
        bail!("report cannot be combined with dry_run or since_hours");
    }
    let day = match &opts.day {
        Some(text) => parse_day(text)?,
        None => today(engine, now)?,
    };
    if opts.report {
        let rows = sweep_report(engine, &day, &opts.projects)?;
        return Ok(json!({ "day": day, "projects": rows }));
    }
    let since_hours = opts
        .since_hours
        .unwrap_or(engine.config.worktree_sweep.since_hours);
    let report = sweep_pass(
        engine,
        &GitSweepProber,
        &McpDispatcher { engine },
        now,
        &day,
        since_hours,
        &opts.projects,
        opts.dry_run,
    )?;
    Ok(json!({
        "day": day,
        "since_hours": since_hours,
        "dry_run": opts.dry_run,
        "projects": report.projects,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upkeep::KindOutcome;
    use std::cell::RefCell;
    use waggledance_core::domain::Run;
    use waggledance_core::{Config, SqliteStore};

    fn swept(verdict: Verdict, dirty: bool) -> WorktreeRow {
        WorktreeRow {
            path: "/p/wt".into(),
            branch: Some("wt/a".into()),
            feature: Some("a".into()),
            ahead: 0,
            dirty,
            last_commit_at: None,
            verdict,
            runs: Vec::new(),
            reason: "why".into(),
            holds: Vec::new(),
            leaders: Vec::new(),
        }
    }

    #[test]
    fn a_proposal_is_turned_back_when_the_worktree_has_an_owner_now() {
        let after = |rows: Result<Vec<WorktreeRow>, String>| {
            let mut doc = json!({
                "worktrees": [{ "path": "/p/wt", "verdict": "propose", "reasons": ["merged"] }],
                "counts": { "total": 1, "keep": 0, "propose": 1 }
            });
            recheck(&mut doc, &rows);
            let row = &doc["worktrees"][0];
            (row["reasons"][0].clone(), doc["counts"]["propose"].clone())
        };
        let one = |v, dirty| Ok(vec![swept(v, dirty)]);
        assert_eq!(
            after(one(Verdict::InFlight, false)),
            (json!("live-owner"), json!(0))
        );
        assert_eq!(
            after(one(Verdict::Unknown, false)),
            (json!("owner-unknown"), json!(0))
        );
        assert_eq!(
            after(one(Verdict::Orphaned, true)),
            (json!("dirty"), json!(0))
        );
        assert_eq!(after(Err("git".into())), (json!("owner-unknown"), json!(0)));
        assert_eq!(
            after(one(Verdict::Promoted, false)),
            (json!("merged"), json!(1))
        );
    }

    struct Canned(Activity);

    impl SweepProber for Canned {
        fn activity(&self, _root: &Path, _since: OffsetDateTime) -> Activity {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct Recording {
        calls: RefCell<Vec<(String, String, String)>>,
    }

    impl Dispatcher for Recording {
        fn dispatch(&self, project: &str, task: &str, request_id: &str) -> Result<String> {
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

    fn selected() -> Activity {
        Activity::Selected {
            linked_worktrees: 2,
            paths: vec!["src/a.rs".into()],
        }
    }

    fn at(text: &str) -> OffsetDateTime {
        OffsetDateTime::parse(text, &Rfc3339).unwrap()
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
                    created_at: "2026-12-09T10:00:00Z".into(),
                    updated_at: "2026-12-09T10:30:00Z".into(),
                },
                None,
            )
            .unwrap();
    }

    fn pass(
        engine: &Engine,
        activity: Activity,
        dispatcher: &Recording,
        only: &[String],
        dry_run: bool,
    ) -> Report {
        sweep_pass(
            engine,
            &Canned(activity),
            dispatcher,
            at("2026-12-09T02:00:00Z"),
            "2026-12-09",
            48,
            only,
            dry_run,
        )
        .unwrap()
    }

    #[test]
    fn a_selected_project_is_dispatched_with_the_skill_and_the_day_request_id() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = pass(&engine, selected(), &dispatcher, &[], false);
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 1);
        let request_id = format!("upkeep-{project}-worktree-sweep-2026-12-09");
        assert_eq!(calls[0].2, request_id);
        let task = &calls[0].1;
        assert!(task.starts_with(&format!("Project: {project}\nDay: 2026-12-09\nSince: 2026-12-07T02:00:00Z\nRequest id: {request_id}\nOlder than days: 30\nMode: dry-run list only")));
        assert!(task.contains("End with the single json block the skill defines."));
        assert!(task.ends_with(SKILL));
        assert_eq!(report.projects[0].outcome, "selected");
        assert_eq!(
            report.projects[0].kinds[0].result,
            KindOutcome::Dispatched {
                request_id,
                run_id: "run-1".into()
            }
        );
        let stored = engine.list_upkeep_dispatches().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].kind, KIND);
    }

    #[test]
    fn a_second_call_the_same_day_is_same_window() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(&engine, selected(), &dispatcher, &[], false);
        put_run(&engine, "run-1", &project, "done");
        let again = pass(&engine, selected(), &dispatcher, &[], false);
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            again.projects[0].kinds[0].result,
            KindOutcome::SameWindow {
                run_id: "run-1".into()
            }
        );
    }

    #[test]
    fn a_call_while_the_last_run_is_open_is_running() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(&engine, selected(), &dispatcher, &[], false);
        put_run(&engine, "run-1", &project, "working");
        let again = pass(&engine, selected(), &dispatcher, &[], false);
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            again.projects[0].kinds[0].result,
            KindOutcome::Running {
                run_id: "run-1".into()
            }
        );
    }

    #[test]
    fn a_dry_run_names_the_request_id_and_writes_nothing() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let report = pass(&engine, selected(), &dispatcher, &[], true);
        assert_eq!(
            report.projects[0].kinds[0].result,
            KindOutcome::WouldDispatch {
                request_id: format!("upkeep-{project}-worktree-sweep-2026-12-09")
            }
        );
        assert!(dispatcher.calls.borrow().is_empty());
        assert!(engine.list_upkeep_dispatches().unwrap().is_empty());
        assert!(engine.list_upkeep_ticks().unwrap().is_empty());
    }

    #[test]
    fn every_non_selected_activity_has_its_own_outcome_and_dispatches_nothing() {
        let (engine, _project, _dir) = engine();
        let dispatcher = Recording::default();
        for (activity, outcome) in [
            (Activity::Inactive, "inactive"),
            (Activity::NoWorktrees, "no-worktrees"),
            (Activity::NotGit, "not-git"),
            (Activity::Error("boom".into()), "skipped"),
        ] {
            let report = pass(&engine, activity, &dispatcher, &[], false);
            assert_eq!(report.projects[0].outcome, outcome);
            assert!(report.projects[0].kinds.is_empty());
        }
        assert!(dispatcher.calls.borrow().is_empty());
    }

    #[test]
    fn an_opted_out_project_is_not_probed_or_dispatched() {
        let (engine, _project, dir) = engine();
        std::fs::write(dir.path().join(".waggledance.toml"), "upkeep = false\n").unwrap();
        let dispatcher = Recording::default();
        let report = pass(&engine, selected(), &dispatcher, &[], false);
        assert_eq!(report.projects[0].outcome, "opted-out");
        assert!(dispatcher.calls.borrow().is_empty());
    }

    #[test]
    fn an_unregistered_project_id_is_unknown_and_narrows_the_rest() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        let only = vec!["ghost".to_string()];
        let report = pass(&engine, selected(), &dispatcher, &only, false);
        assert_eq!(report.projects.len(), 1);
        assert_eq!(report.projects[0].project, "ghost");
        assert_eq!(report.projects[0].outcome, "unknown-project");
        assert!(dispatcher.calls.borrow().is_empty());
        let only = vec![project.clone()];
        let report = pass(&engine, selected(), &dispatcher, &only, false);
        assert_eq!(report.projects[0].project, project);
        assert_eq!(report.projects[0].outcome, "selected");
    }

    #[test]
    fn the_day_must_be_a_calendar_date() {
        assert_eq!(parse_day("2026-12-09").unwrap(), "2026-12-09");
        for bad in [
            "20261209",
            "2026-13-01",
            "2026-02-30",
            "2026-1-9",
            "today",
            "",
        ] {
            assert!(parse_day(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_default_day_follows_the_configured_offset() {
        let mut config = Config::default();
        config.upkeep = Some(waggledance_core::config::UpkeepConfig {
            daily_utc_offset: Some("+07:00".into()),
            ..Default::default()
        });
        let shifted = Engine::new(SqliteStore::open_in_memory().unwrap(), config);
        assert_eq!(
            today(&shifted, at("2026-12-08T20:00:00Z")).unwrap(),
            "2026-12-09"
        );
        let (plain, _, _dir) = engine();
        assert_eq!(
            today(&plain, at("2026-12-08T20:00:00Z")).unwrap(),
            "2026-12-08"
        );
    }

    #[test]
    fn report_conflicts_with_dry_run_and_since_hours() {
        let (engine, _project, _dir) = engine();
        for opts in [
            SweepOptions {
                report: true,
                dry_run: true,
                ..Default::default()
            },
            SweepOptions {
                report: true,
                since_hours: Some(1),
                ..Default::default()
            },
        ] {
            assert!(run_at(&engine, &opts, at("2026-12-09T02:00:00Z")).is_err());
        }
    }

    fn dispatched_with(engine: &Engine, project: &str, transcript: Option<&str>) {
        put_run(engine, "run-1", project, "done");
        engine
            .upsert_upkeep_dispatch(&UpkeepDispatch {
                project_id: project.into(),
                kind: KIND.into(),
                request_id: request_id(project, "2026-12-09"),
                run_id: "run-1".into(),
                dispatched_at: "2026-12-09T02:00:00Z".into(),
            })
            .unwrap();
        if let Some(t) = transcript {
            engine.set_run_final_transcript("run-1", t).unwrap();
        }
    }

    #[test]
    fn the_report_returns_the_last_json_block_of_the_final_transcript() {
        let (engine, project, _dir) = engine();
        let transcript = "```json\n{\"skill\":\"other\"}\n```\nnotes\n```json\n{\"skill\":\"worktree-sweep\",\"counts\":{\"total\":3}}\n```\n";
        dispatched_with(&engine, &project, Some(transcript));
        let rows = sweep_report(&engine, "2026-12-09", &[]).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].project, project);
        assert_eq!(rows[0].run_id, "run-1");
        assert_eq!(rows[0].status, "done");
        assert_eq!(rows[0].updated_at, "2026-12-09T10:30:00Z");
        assert_eq!(rows[0].note, None);
        assert_eq!(
            rows[0].result,
            Some(json!({"skill": "worktree-sweep", "counts": {"total": 3}}))
        );
    }

    #[test]
    fn a_missing_or_broken_block_is_null_with_a_note() {
        let (engine, project, _dir) = engine();
        dispatched_with(&engine, &project, None);
        let rows = sweep_report(&engine, "2026-12-09", &[]).unwrap();
        assert_eq!(
            (rows[0].result.clone(), rows[0].note.as_deref()),
            (None, Some("no-report-yet"))
        );
        engine
            .set_run_final_transcript("run-1", "all done, no block")
            .unwrap();
        let rows = sweep_report(&engine, "2026-12-09", &[]).unwrap();
        assert_eq!(rows[0].note.as_deref(), Some("no-report-yet"));
        for bad in [
            "```json\n{not json\n```",
            "```json\n{\"skill\":\"other\"}\n```",
        ] {
            engine.set_run_final_transcript("run-1", bad).unwrap();
            let rows = sweep_report(&engine, "2026-12-09", &[]).unwrap();
            assert_eq!(rows[0].result, None);
            assert_eq!(rows[0].note.as_deref(), Some("unparsable-report"), "{bad}");
        }
    }

    #[test]
    fn the_report_keeps_only_the_asked_day_and_projects() {
        let (engine, project, _dir) = engine();
        dispatched_with(&engine, &project, None);
        assert!(sweep_report(&engine, "2026-12-08", &[]).unwrap().is_empty());
        assert!(sweep_report(&engine, "2026-12-09", &["other".into()])
            .unwrap()
            .is_empty());
        assert_eq!(
            sweep_report(&engine, "2026-12-09", &[project])
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn the_dispatched_task_carries_the_dry_run_rules_and_the_forbidden_list() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(&engine, selected(), &dispatcher, &[], false);
        let calls = dispatcher.calls.borrow();
        let task = &calls[0].1;
        let request_id = format!("upkeep-{project}-worktree-sweep-2026-12-09");
        assert!(task.starts_with(&format!("Project: {project}\n")));
        assert!(task.contains(&format!("\nRequest id: {request_id}\n")));
        for needle in [
            "git merge-tree --write-tree",
            "## 2. Forbidden",
            "`bee worktree prune` without `--dry-run`",
            "`git worktree remove`",
            "`git branch -d`, `git branch -D`",
            "`git reset`, `git checkout`",
            "teardown scripts, hooks",
            "\"skill\":\"worktree-sweep\"",
        ] {
            assert!(task.contains(needle), "{needle}");
        }
    }

    #[test]
    fn a_new_day_after_the_run_ended_dispatches_again() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(&engine, selected(), &dispatcher, &[], false);
        put_run(&engine, "run-1", &project, "done");
        let next = sweep_pass(
            &engine,
            &Canned(selected()),
            &dispatcher,
            at("2026-12-10T02:00:00Z"),
            "2026-12-10",
            48,
            &[],
            false,
        )
        .unwrap();
        let request_id = format!("upkeep-{project}-worktree-sweep-2026-12-10");
        assert_eq!(
            next.projects[0].kinds[0].result,
            KindOutcome::Dispatched {
                request_id: request_id.clone(),
                run_id: "run-2".into()
            }
        );
        assert_eq!(dispatcher.calls.borrow().len(), 2);
        assert_eq!(dispatcher.calls.borrow()[1].2, request_id);
    }

    #[test]
    fn a_dry_run_after_a_real_dispatch_leaves_dispatches_and_ticks_as_they_were() {
        let (engine, project, _dir) = engine();
        let dispatcher = Recording::default();
        pass(&engine, selected(), &dispatcher, &[], false);
        put_run(&engine, "run-1", &project, "done");
        let dispatches = format!("{:?}", engine.list_upkeep_dispatches().unwrap());
        let ticks = format!("{:?}", engine.list_upkeep_ticks().unwrap());
        assert!(!engine.list_upkeep_ticks().unwrap().is_empty());
        let dry = sweep_pass(
            &engine,
            &Canned(selected()),
            &dispatcher,
            at("2026-12-10T02:00:00Z"),
            "2026-12-10",
            48,
            &[],
            true,
        )
        .unwrap();
        assert_eq!(
            dry.projects[0].kinds[0].result,
            KindOutcome::WouldDispatch {
                request_id: format!("upkeep-{project}-worktree-sweep-2026-12-10")
            }
        );
        assert_eq!(dispatcher.calls.borrow().len(), 1);
        assert_eq!(
            format!("{:?}", engine.list_upkeep_dispatches().unwrap()),
            dispatches
        );
        assert_eq!(format!("{:?}", engine.list_upkeep_ticks().unwrap()), ticks);
    }
}

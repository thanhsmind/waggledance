use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use waggledance_core::repository::{NightlyReview, ReportRun};
use waggledance_core::Engine;

use crate::intake::Dispatcher;

const DEFAULT_WINDOW_HOURS: i64 = 24;
const STALE_AFTER_HOURS: i64 = 24;
const OPEN: [&str; 3] = ["queued", "working", "blocked"];
const TASK_LISTED: usize = 10;
const KINDS: [&str; 5] = ["lost", "timeout", "rejected", "unverified", "stale"];

fn parse(at: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339).ok()
}

fn valid_event_id(id: &str) -> bool {
    crate::verification::valid_request_id(id) && !id.contains(':') && id.len() <= 64
}

fn is_stale(run: &ReportRun, now: OffsetDateTime) -> bool {
    if !OPEN.contains(&run.status.as_str()) {
        return false;
    }
    [Some(run.updated_at.as_str()), run.last_signal_at.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(parse)
        .max()
        .is_some_and(|at| now - at > Duration::hours(STALE_AFTER_HOURS))
}

fn kind_of(run: &ReportRun, now: OffsetDateTime) -> Option<&'static str> {
    match run.status.as_str() {
        "lost" => Some("lost"),
        "timeout" => Some("timeout"),
        "done" => match run.verification.as_deref() {
            Some("verified") => None,
            Some("rejected") => Some("rejected"),
            _ => Some("unverified"),
        },
        _ => is_stale(run, now).then_some("stale"),
    }
}

fn reasons_of(engine: &Engine, run: &ReportRun, kind: &str) -> Vec<String> {
    match kind {
        "lost" | "timeout" => {
            let reason = engine
                .run_transitions(&run.id)
                .unwrap_or_default()
                .into_iter()
                .rev()
                .find(|t| t.applied && t.to_status == kind)
                .and_then(|t| t.reason)
                .filter(|r| !r.is_empty())
                .unwrap_or_else(|| format!("run went {kind} with no recorded reason"));
            vec![reason]
        }
        "stale" => vec![format!(
            "{} and silent since {}",
            run.status,
            run.last_signal_at.as_deref().unwrap_or(&run.updated_at)
        )],
        _ => match crate::verification::facts(engine, &run.id) {
            Ok(facts) => facts
                .reasons
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|r| r.as_str().map_or_else(|| r.to_string(), str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            Err(e) => vec![format!("verification lookup failed: {e}")],
        },
    }
}

fn count_of(report: &Value, project: &str) -> Option<u64> {
    report["projects"]
        .as_array()?
        .iter()
        .find(|p| p["project_id"] == project)
        .and_then(|p| p["failure_count"].as_u64())
}

fn task_for(event_id: &str, since: &str, failures: &[Value]) -> String {
    let mut lines = vec![format!(
        "Nightly review {event_id}: {} failed run(s) since {since}. Look into each one, then report what you found and propose a fix. Do not edit framework files.",
        failures.len()
    )];
    for f in failures.iter().take(TASK_LISTED) {
        lines.push(format!(
            "- run {} {}: {}",
            f["run_id"].as_str().unwrap_or(""),
            f["kind"].as_str().unwrap_or(""),
            f["reasons"]
                .as_array()
                .map(|r| r
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; "))
                .unwrap_or_default()
        ));
    }
    if failures.len() > TASK_LISTED {
        lines.push(format!("- and {} more", failures.len() - TASK_LISTED));
    }
    lines.join("\n")
}

pub fn review(
    engine: &Engine,
    dispatcher: &dyn Dispatcher,
    event_id: &str,
    since: Option<&str>,
    now: OffsetDateTime,
) -> Result<Value> {
    if !valid_event_id(event_id) {
        return Err(anyhow!(
            "event id must be 1-64 characters of letters, digits, . _ - and no colon"
        ));
    }
    if let Some(stored) = engine.nightly_review(event_id)? {
        return Ok(serde_json::from_str(&stored.report_json)?);
    }
    let previous = engine.latest_nightly_review()?;
    let previous_report: Option<Value> = previous
        .as_ref()
        .and_then(|p| serde_json::from_str(&p.report_json).ok());
    let since = match since {
        Some(text) => {
            parse(text).ok_or_else(|| anyhow!("--since must be an RFC 3339 timestamp"))?;
            text.to_string()
        }
        None => match &previous {
            Some(p) => p.created_at.clone(),
            None => (now - Duration::hours(DEFAULT_WINDOW_HOURS)).format(&Rfc3339)?,
        },
    };

    let mut per_project: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for run in engine.store.report_rows(&since)? {
        if let Some(kind) = kind_of(&run, now) {
            per_project
                .entry(run.project_id.clone())
                .or_default()
                .push(json!({
                    "run_id": run.id,
                    "kind": kind,
                    "reasons": reasons_of(engine, &run, kind),
                }));
        }
    }

    let mut projects = Vec::new();
    for (project, failures) in &per_project {
        let request_id = format!("nightly:{event_id}:{project}");
        let run_id =
            dispatcher.dispatch(project, &task_for(event_id, &since, failures), &request_id)?;
        let mut counts = serde_json::Map::new();
        for kind in KINDS {
            counts.insert(
                kind.to_string(),
                json!(failures.iter().filter(|f| f["kind"] == kind).count()),
            );
        }
        projects.push(json!({
            "project_id": project,
            "failure_count": failures.len(),
            "counts": counts,
            "failures": failures,
            "request_id": request_id,
            "dispatched_run_id": run_id,
        }));
    }

    let mut remeasure = Vec::new();
    let mut seen: Vec<&str> = per_project.keys().map(String::as_str).collect();
    if let Some(prev) = &previous_report {
        for p in prev["projects"].as_array().into_iter().flatten() {
            if let Some(id) = p["project_id"].as_str() {
                if !seen.contains(&id) {
                    seen.push(id);
                }
            }
        }
    }
    seen.sort_unstable();
    for project in seen {
        let current = per_project.get(project).map_or(0, Vec::len) as u64;
        let before = previous_report
            .as_ref()
            .map(|r| count_of(r, project).unwrap_or(0));
        remeasure.push(json!({
            "project_id": project,
            "previous": before,
            "current": current,
            "delta": before.map(|b| current as i64 - b as i64),
        }));
    }

    let report = json!({
        "event_id": event_id,
        "created_at": now.format(&Rfc3339)?,
        "since": since,
        "previous_event_id": previous.as_ref().map(|p| p.event_id.clone()),
        "projects": projects,
        "remeasure": {
            "against": previous.as_ref().map(|p| p.event_id.clone()),
            "projects": remeasure,
        },
    });
    let stored = NightlyReview {
        event_id: event_id.to_string(),
        created_at: report["created_at"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        report_json: report.to_string(),
    };
    if engine.insert_nightly_review(&stored)? {
        return Ok(report);
    }
    match engine.nightly_review(event_id)? {
        Some(winner) => Ok(serde_json::from_str(&winner.report_json)?),
        None => Err(anyhow!("nightly review {event_id} could not be stored")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use waggledance_core::domain::{Project, Run, RunResultRow};
    use waggledance_core::{Config, SqliteStore};

    struct Recording {
        calls: RefCell<Vec<(String, String, String)>>,
        fail: bool,
    }

    impl Recording {
        fn new() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                fail: false,
            }
        }
    }

    impl Dispatcher for Recording {
        fn dispatch(&self, project: &str, task: &str, request_id: &str) -> Result<String> {
            if self.fail {
                return Err(anyhow!("paseo is down"));
            }
            self.calls
                .borrow_mut()
                .push((project.into(), task.into(), request_id.into()));
            Ok(format!("run-{}", self.calls.borrow().len()))
        }
    }

    fn at(text: &str) -> OffsetDateTime {
        parse(text).unwrap()
    }

    fn engine() -> Engine {
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        for id in ["alpha", "beta"] {
            engine
                .store
                .upsert_project(&Project {
                    id: id.into(),
                    name: id.into(),
                    root_path: format!("/{id}").into(),
                    created_at: "2026-12-01T00:00:00Z".into(),
                    last_seen_at: "2026-12-01T00:00:00Z".into(),
                    orchestration_enabled: false,
                })
                .unwrap();
        }
        engine
    }

    fn seed(engine: &Engine, id: &str, project: &str, created: &str) {
        let run = Run {
            id: id.into(),
            project_id: project.into(),
            pane_id: "paseo:x".into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: "m".into(),
            status: "working".into(),
            created_at: created.into(),
            updated_at: created.into(),
        };
        engine
            .store
            .insert_leader_run(&run, None, None, None, None, false, &Default::default())
            .unwrap();
    }

    fn move_to(engine: &Engine, id: &str, status: &str, when: &str, reason: Option<&str>) {
        engine
            .store
            .update_run_status(id, status, when, None, None, "test", reason)
            .unwrap();
    }

    fn verdict(engine: &Engine, id: &str, project: &str, verification: &str, reasons: &str) {
        engine
            .store
            .insert_run_result(&RunResultRow {
                run_id: Some(id.into()),
                request_id: Some(format!("req-{id}")),
                project_id: project.into(),
                schema: Some("bee.result/v1".into()),
                digest: format!("digest-{id}"),
                raw: "{}".into(),
                verification: verification.into(),
                reasons: reasons.into(),
                bee_claim: None,
                received_at: "2026-12-18T00:00:00Z".into(),
                late: false,
            })
            .unwrap();
    }

    fn fixture() -> Engine {
        let engine = engine();
        seed(&engine, "a1", "alpha", "2026-12-18T01:00:00Z");
        move_to(
            &engine,
            "a1",
            "lost",
            "2026-12-18T02:00:00Z",
            Some("pane vanished"),
        );
        seed(&engine, "a2", "alpha", "2026-12-18T03:00:00Z");
        move_to(&engine, "a2", "done", "2026-12-18T04:00:00Z", None);
        verdict(
            &engine,
            "a2",
            "alpha",
            "rejected",
            "[\"criterion c1 failed\"]",
        );
        seed(&engine, "a3", "alpha", "2026-12-18T05:00:00Z");
        move_to(&engine, "a3", "done", "2026-12-18T06:00:00Z", None);
        verdict(&engine, "a3", "alpha", "verified", "[]");
        seed(&engine, "b1", "beta", "2026-12-18T05:00:00Z");
        move_to(&engine, "b1", "done", "2026-12-18T06:00:00Z", None);
        verdict(&engine, "b1", "beta", "verified", "[]");
        seed(&engine, "b2", "beta", "2026-12-18T07:00:00Z");
        engine
            .store
            .touch_run_signal("b2", "2026-12-18T07:00:00Z")
            .unwrap();
        engine
    }

    const NOW: &str = "2026-12-18T23:30:00Z";

    #[test]
    fn failures_per_project_get_one_dispatch_each_with_a_derived_request_id() {
        let engine = fixture();
        let dispatcher = Recording::new();
        let report = review(&engine, &dispatcher, "ev1", None, at(NOW)).unwrap();
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "alpha");
        assert_eq!(calls[0].2, "nightly:ev1:alpha");
        assert!(
            calls[0].1.contains("a1 lost: pane vanished"),
            "{}",
            calls[0].1
        );
        assert!(
            calls[0].1.contains("a2 rejected: criterion c1 failed"),
            "{}",
            calls[0].1
        );
        let projects = report["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0]["failure_count"], 2);
        assert_eq!(projects[0]["counts"]["lost"], 1);
        assert_eq!(projects[0]["counts"]["rejected"], 1);
        assert_eq!(projects[0]["dispatched_run_id"], "run-1");
    }

    #[test]
    fn the_same_event_id_returns_the_stored_report_and_never_dispatches_again() {
        let engine = fixture();
        let dispatcher = Recording::new();
        let first = review(&engine, &dispatcher, "ev1", None, at(NOW)).unwrap();
        move_to(&engine, "a3", "lost", "2026-12-18T23:00:00Z", Some("later"));
        let second = review(
            &engine,
            &dispatcher,
            "ev1",
            None,
            at("2026-12-19T23:30:00Z"),
        )
        .unwrap();
        assert_eq!(first, second);
        assert_eq!(dispatcher.calls.borrow().len(), 1);
    }

    #[test]
    fn a_stale_open_run_is_a_failure_and_a_fresh_one_is_not() {
        let engine = fixture();
        let dispatcher = Recording::new();
        let report = review(
            &engine,
            &dispatcher,
            "ev1",
            None,
            at("2026-12-19T23:00:00Z"),
        )
        .unwrap();
        let beta = report["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["project_id"] == "beta")
            .unwrap();
        assert_eq!(beta["counts"]["stale"], 1);
        assert_eq!(beta["failures"][0]["run_id"], "b2");
        let fresh = review(&fixture(), &Recording::new(), "ev2", None, at(NOW)).unwrap();
        assert!(fresh["projects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["project_id"] != "beta"));
    }

    #[test]
    fn the_next_review_covers_since_the_previous_one_and_re_measures() {
        let engine = fixture();
        let dispatcher = Recording::new();
        let first = review(&engine, &dispatcher, "ev1", None, at(NOW)).unwrap();
        engine
            .store
            .touch_run_signal("b2", "2026-12-19T20:00:00Z")
            .unwrap();
        seed(&engine, "a4", "alpha", "2026-12-19T01:00:00Z");
        move_to(
            &engine,
            "a4",
            "timeout",
            "2026-12-19T02:00:00Z",
            Some("no signal"),
        );
        let second = review(
            &engine,
            &dispatcher,
            "ev2",
            None,
            at("2026-12-19T23:30:00Z"),
        )
        .unwrap();
        assert_eq!(second["since"], first["created_at"]);
        assert_eq!(second["previous_event_id"], "ev1");
        let alpha = &second["projects"][0];
        assert_eq!(alpha["failure_count"], 1);
        assert_eq!(alpha["failures"][0]["run_id"], "a4");
        let row = second["remeasure"]["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["project_id"] == "alpha")
            .unwrap();
        assert_eq!(row["previous"], 2);
        assert_eq!(row["current"], 1);
        assert_eq!(row["delta"], -1);
        let calls = dispatcher.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].2, "nightly:ev2:alpha");
    }

    #[test]
    fn an_explicit_since_overrides_the_default_window() {
        let engine = fixture();
        let report = review(
            &engine,
            &Recording::new(),
            "ev1",
            Some("2026-12-18T03:30:00Z"),
            at(NOW),
        )
        .unwrap();
        assert_eq!(report["since"], "2026-12-18T03:30:00Z");
        let alpha = &report["projects"][0];
        let ids: Vec<&str> = alpha["failures"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["run_id"].as_str())
            .collect();
        assert_eq!(ids, vec!["a2"]);
    }

    #[test]
    fn a_failed_dispatch_stores_nothing_so_a_replay_can_finish() {
        let engine = fixture();
        let down = Recording {
            fail: true,
            ..Recording::new()
        };
        assert!(review(&engine, &down, "ev1", None, at(NOW)).is_err());
        assert!(engine.nightly_review("ev1").unwrap().is_none());
        let up = Recording::new();
        review(&engine, &up, "ev1", None, at(NOW)).unwrap();
        assert_eq!(up.calls.borrow().len(), 1);
    }

    #[test]
    fn a_review_with_no_failures_dispatches_nothing_and_is_still_stored() {
        let engine = engine();
        let dispatcher = Recording::new();
        let report = review(&engine, &dispatcher, "quiet", None, at(NOW)).unwrap();
        assert!(dispatcher.calls.borrow().is_empty());
        assert_eq!(report["projects"], json!([]));
        assert!(engine.nightly_review("quiet").unwrap().is_some());
    }

    #[test]
    fn an_event_id_with_a_colon_or_a_bad_since_is_refused() {
        let engine = engine();
        let dispatcher = Recording::new();
        assert!(review(&engine, &dispatcher, "a:b", None, at(NOW)).is_err());
        assert!(review(&engine, &dispatcher, "", None, at(NOW)).is_err());
        assert!(review(&engine, &dispatcher, "ok", Some("yesterday"), at(NOW)).is_err());
        assert!(engine.nightly_review("ok").unwrap().is_none());
    }
}

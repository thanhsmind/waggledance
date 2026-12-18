use anyhow::Result;
use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use waggledance_core::domain::{Run, RunRecord};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::repository::StatusWrite;
use waggledance_core::Engine;

use crate::herdr::wire::Snapshot;
use crate::herdr::Herdr;
use crate::paseo::{Paseo, PaseoError};

pub const SILENT_AFTER: time::Duration = time::Duration::hours(24);
pub const ACTOR: &str = "reconcile";
pub const REASON: &str = "reconcile: no signal >24h";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Fresh,
    AliveSilent,
    CloseLost,
    Unknown,
}

fn parse(stamp: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(stamp, &Rfc3339).ok()
}

pub fn last_signal(run: &Run, last_signal_at: Option<&str>) -> Option<OffsetDateTime> {
    let updated = parse(&run.updated_at)?;
    match last_signal_at.map(parse) {
        Some(Some(signal)) => Some(signal.max(updated)),
        Some(None) => None,
        None => Some(updated),
    }
}

pub fn is_silent(run: &Run, last_signal_at: Option<&str>, now: OffsetDateTime) -> bool {
    match last_signal(run, last_signal_at) {
        Some(at) => now - at > SILENT_AFTER,
        None => false,
    }
}

pub fn classify(
    run: &Run,
    last_signal_at: Option<&str>,
    now: OffsetDateTime,
    agent_alive: Option<bool>,
) -> Verdict {
    let Some(at) = last_signal(run, last_signal_at) else {
        return Verdict::Unknown;
    };
    if now - at <= SILENT_AFTER {
        return Verdict::Fresh;
    }
    match agent_alive {
        Some(true) => Verdict::AliveSilent,
        Some(false) => Verdict::CloseLost,
        None => Verdict::Unknown,
    }
}

#[async_trait]
pub trait Liveness: Send + Sync {
    async fn agent_alive(&self, pane_id: &str) -> Option<bool>;
}

pub struct LiveAgents<'a> {
    paseo: &'a dyn Paseo,
    herdr: &'a dyn Herdr,
    snapshot: tokio::sync::OnceCell<Option<Snapshot>>,
}

impl<'a> LiveAgents<'a> {
    pub fn new(paseo: &'a dyn Paseo, herdr: &'a dyn Herdr) -> Self {
        Self {
            paseo,
            herdr,
            snapshot: tokio::sync::OnceCell::new(),
        }
    }
}

#[async_trait]
impl Liveness for LiveAgents<'_> {
    async fn agent_alive(&self, pane_id: &str) -> Option<bool> {
        if let Some(agent) = pane_id.strip_prefix("paseo:") {
            return match self.paseo.inspect(agent).await {
                Ok(state) => Some(!state.archived),
                Err(PaseoError::Reported { code, .. }) if code == "AGENT_NOT_FOUND" => Some(false),
                Err(_) => None,
            };
        }
        let snapshot = self
            .snapshot
            .get_or_init(|| async { self.herdr.snapshot().await.ok() })
            .await
            .as_ref()?;
        Some(
            snapshot.panes.iter().any(|p| p.pane_id == pane_id)
                || snapshot.agents.iter().any(|a| a.pane_id == pane_id),
        )
    }
}

pub struct Silent {
    pub record: RunRecord,
    pub last_signal_at: Option<String>,
}

pub fn silent_open_runs(
    engine: &Engine,
    project: Option<&str>,
    now: OffsetDateTime,
) -> Result<Vec<Silent>> {
    let mut silent = Vec::new();
    for record in engine.list_open_runs()? {
        if project.is_some_and(|p| p != record.run.project_id) {
            continue;
        }
        let last_signal_at = engine.run_last_signal(&record.run.id)?;
        if is_silent(&record.run, last_signal_at.as_deref(), now) {
            silent.push(Silent {
                record,
                last_signal_at,
            });
        }
    }
    Ok(silent)
}

pub fn stale_count(engine: &Engine, now: OffsetDateTime) -> Result<usize> {
    Ok(silent_open_runs(engine, None, now)?.len())
}

pub fn stale_line(count: usize) -> String {
    format!("stale runs: {count} open run(s) silent >24h")
}

pub async fn reconcile(
    engine: &Engine,
    liveness: &dyn Liveness,
    project: Option<&str>,
    apply: bool,
    now: OffsetDateTime,
) -> Result<Value> {
    let mut rows = Vec::new();
    let mut closed = 0usize;
    for silent in silent_open_runs(engine, project, now)? {
        let run = &silent.record.run;
        let alive = liveness.agent_alive(&run.pane_id).await;
        let verdict = classify(run, silent.last_signal_at.as_deref(), now, alive);
        let mut row = json!({
            "run_id": run.id,
            "project_id": run.project_id,
            "status": run.status,
            "pane_id": run.pane_id,
            "updated_at": run.updated_at,
            "last_signal_at": silent.last_signal_at,
            "verdict": verdict,
        });
        if apply && verdict == Verdict::CloseLost {
            let outcome = match engine.update_run_status(
                &run.id,
                "lost",
                &now_rfc3339(),
                None,
                None,
                ACTOR,
                Some(REASON),
            ) {
                Ok(StatusWrite::Applied) => {
                    closed += 1;
                    "closed".to_string()
                }
                Ok(StatusWrite::Refused { current }) => format!("refused: already {current}"),
                Ok(StatusWrite::Missing) => "refused: run missing".to_string(),
                Err(e) => format!("error: {e}"),
            };
            row["result"] = json!(outcome);
        }
        rows.push(row);
    }
    Ok(json!({
        "applied": apply,
        "silent_after_hours": 24,
        "closed": closed,
        "runs": rows,
    }))
}

pub fn run_cli(project: Option<&str>, apply: bool) -> Result<Value> {
    let engine = crate::runtime::build_engine()?;
    let paseo = crate::paseo::PaseoCli::new(&engine.config.paseo);
    let socket = crate::herdr::socket::default_socket_path()
        .unwrap_or_else(|_| std::path::PathBuf::from("/nonexistent/herdr.sock"));
    let herdr = crate::herdr::socket::SocketHerdr::new(socket);
    let liveness = LiveAgents::new(&paseo, &herdr);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(reconcile(
        &engine,
        &liveness,
        project,
        apply,
        OffsetDateTime::now_utc(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use waggledance_core::repository::Requeue;
    use waggledance_core::SqliteStore;

    fn at(hours_ago: i64, now: OffsetDateTime) -> String {
        (now - time::Duration::hours(hours_ago))
            .format(&Rfc3339)
            .unwrap()
    }

    fn run(id: &str, pane: &str, status: &str, updated_at: &str) -> Run {
        Run {
            id: id.into(),
            project_id: "p1".into(),
            pane_id: pane.into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: "m".into(),
            status: status.into(),
            created_at: updated_at.into(),
            updated_at: updated_at.into(),
        }
    }

    struct Fake(HashMap<String, Option<bool>>);

    #[async_trait]
    impl Liveness for Fake {
        async fn agent_alive(&self, pane_id: &str) -> Option<bool> {
            self.0.get(pane_id).copied().flatten()
        }
    }

    fn engine_with(rows: &[(&str, &str, &str, i64)], now: OffsetDateTime) -> Engine {
        let engine = Engine::new(
            SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        for (id, pane, status, hours) in rows {
            let stamp = at(*hours, now);
            engine
                .insert_run(&run(id, pane, status, &stamp), None)
                .unwrap();
        }
        engine
    }

    #[test]
    fn classify_a_recent_run_is_fresh_whatever_the_agent_says() {
        let now = OffsetDateTime::now_utc();
        let r = run("r", "paseo:a", "working", &at(23, now));
        assert_eq!(classify(&r, None, now, Some(false)), Verdict::Fresh);
        assert_eq!(classify(&r, None, now, None), Verdict::Fresh);
    }

    #[test]
    fn classify_uses_the_later_of_last_signal_and_updated_at() {
        let now = OffsetDateTime::now_utc();
        let r = run("r", "paseo:a", "working", &at(48, now));
        let fresh_signal = at(1, now);
        assert_eq!(
            classify(&r, Some(&fresh_signal), now, Some(false)),
            Verdict::Fresh
        );
        let old_signal = at(72, now);
        assert_eq!(
            classify(&r, Some(&old_signal), now, Some(false)),
            Verdict::CloseLost
        );
    }

    #[test]
    fn classify_a_silent_run_follows_its_agents_liveness() {
        let now = OffsetDateTime::now_utc();
        let r = run("r", "paseo:a", "working", &at(30, now));
        assert_eq!(classify(&r, None, now, Some(true)), Verdict::AliveSilent);
        assert_eq!(classify(&r, None, now, Some(false)), Verdict::CloseLost);
        assert_eq!(classify(&r, None, now, None), Verdict::Unknown);
    }

    #[test]
    fn classify_an_unparsable_stamp_is_unknown() {
        let now = OffsetDateTime::now_utc();
        let r = run("r", "paseo:a", "working", "garbage");
        assert_eq!(classify(&r, None, now, Some(false)), Verdict::Unknown);
        let good = run("r", "paseo:a", "working", &at(30, now));
        assert_eq!(
            classify(&good, Some("garbage"), now, Some(false)),
            Verdict::Unknown
        );
    }

    #[tokio::test]
    async fn a_dry_run_lists_verdicts_and_writes_nothing() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(&[("old", "paseo:gone", "working", 30)], now);
        let live = Fake(HashMap::from([("paseo:gone".to_string(), Some(false))]));
        let out = reconcile(&engine, &live, None, false, now).await.unwrap();
        assert_eq!(out["runs"][0]["verdict"], "close_lost");
        assert!(out["runs"][0].get("result").is_none());
        assert_eq!(engine.get_run("old").unwrap().unwrap().status, "working");
        assert!(engine
            .run_transitions("old")
            .unwrap()
            .iter()
            .all(|t| t.actor != ACTOR));
    }

    #[tokio::test]
    async fn apply_closes_only_close_lost_rows_through_the_guarded_path() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(
            &[
                ("gone", "paseo:gone", "working", 30),
                ("alive", "paseo:alive", "queued", 30),
                ("unknown", "paseo:unknown", "blocked", 30),
                ("fresh", "paseo:fresh", "working", 2),
                ("done", "paseo:done", "done", 30),
            ],
            now,
        );
        let live = Fake(HashMap::from([
            ("paseo:gone".to_string(), Some(false)),
            ("paseo:alive".to_string(), Some(true)),
            ("paseo:unknown".to_string(), None),
            ("paseo:fresh".to_string(), Some(false)),
            ("paseo:done".to_string(), Some(false)),
        ]));
        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["closed"], 1);
        assert_eq!(out["runs"].as_array().unwrap().len(), 3);
        let status = |id: &str| engine.get_run(id).unwrap().unwrap().status;
        assert_eq!(status("gone"), "lost");
        assert_eq!(status("alive"), "queued");
        assert_eq!(status("unknown"), "blocked");
        assert_eq!(status("fresh"), "working");
        assert_eq!(status("done"), "done");
        let transitions = engine.run_transitions("gone").unwrap();
        let last = transitions.last().unwrap();
        assert_eq!(last.actor, ACTOR);
        assert_eq!(last.reason.as_deref(), Some(REASON));
        assert!(last.applied);
    }

    #[tokio::test]
    async fn the_project_filter_leaves_other_projects_alone() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(&[("a", "paseo:a", "working", 30)], now);
        let live = Fake(HashMap::from([("paseo:a".to_string(), Some(false))]));
        let out = reconcile(&engine, &live, Some("other"), true, now)
            .await
            .unwrap();
        assert_eq!(out["runs"].as_array().unwrap().len(), 0);
        assert_eq!(engine.get_run("a").unwrap().unwrap().status, "working");
    }

    #[tokio::test]
    async fn an_alive_but_silent_run_is_kept_and_still_warned() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(&[("r", "paseo:alive", "working", 30)], now);
        let live = Fake(HashMap::from([("paseo:alive".to_string(), Some(true))]));
        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["closed"], 0);
        assert_eq!(out["runs"][0]["run_id"], "r");
        assert_eq!(out["runs"][0]["verdict"], "alive_silent");
        assert!(out["runs"][0].get("result").is_none());
        assert_eq!(engine.get_run("r").unwrap().unwrap().status, "working");
        assert_eq!(stale_count(&engine, now).unwrap(), 1);
    }

    #[tokio::test]
    async fn an_unknown_liveness_run_is_kept() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(&[("r", "paseo:unreachable", "working", 30)], now);
        let live = Fake(HashMap::new());
        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["closed"], 0);
        assert_eq!(out["runs"][0]["verdict"], "unknown");
        assert!(out["runs"][0].get("result").is_none());
        assert_eq!(engine.get_run("r").unwrap().unwrap().status, "working");
    }

    #[tokio::test]
    async fn a_blocked_run_silent_30h_with_no_agent_closes_lost() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(&[("r", "pane-gone", "blocked", 30)], now);
        let live = Fake(HashMap::from([("pane-gone".to_string(), Some(false))]));
        let dry = reconcile(&engine, &live, None, false, now).await.unwrap();
        assert_eq!(dry["runs"][0]["verdict"], "close_lost");
        assert_eq!(engine.get_run("r").unwrap().unwrap().status, "blocked");
        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["closed"], 1);
        assert_eq!(out["runs"][0]["result"], "closed");
        assert_eq!(engine.get_run("r").unwrap().unwrap().status, "lost");
        let last = engine.run_transitions("r").unwrap().pop().unwrap();
        assert_eq!(last.actor, ACTOR);
        assert_eq!(last.reason.as_deref(), Some(REASON));
        let again = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(again["runs"].as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn a_terminal_run_is_never_listed() {
        let now = OffsetDateTime::now_utc();
        let terminal = ["done", "lost", "dismissed", "timeout"];
        let rows: Vec<(&str, &str, &str, i64)> =
            terminal.iter().map(|s| (*s, "pane-gone", *s, 99)).collect();
        let engine = engine_with(&rows, now);
        let live = Fake(HashMap::from([("pane-gone".to_string(), Some(false))]));
        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["runs"].as_array().unwrap().len(), 0);
        assert_eq!(out["closed"], 0);
        assert_eq!(stale_count(&engine, now).unwrap(), 0);
        for status in terminal {
            assert_eq!(engine.get_run(status).unwrap().unwrap().status, status);
        }
    }

    #[test]
    fn stale_count_counts_open_runs_silent_over_a_day() {
        let now = OffsetDateTime::now_utc();
        let engine = engine_with(
            &[
                ("a", "p:a", "working", 30),
                ("b", "p:b", "queued", 25),
                ("c", "p:c", "working", 1),
                ("d", "p:d", "done", 99),
            ],
            now,
        );
        assert_eq!(stale_count(&engine, now).unwrap(), 2);
        assert_eq!(stale_line(2), "stale runs: 2 open run(s) silent >24h");
    }

    #[tokio::test]
    async fn nine_old_working_runs_close_once_across_a_restart_and_a_retry() {
        let now = OffsetDateTime::now_utc();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("registry.db");
        assert!(db.starts_with(dir.path()));
        let open = || {
            Engine::new(
                SqliteStore::open(&db).unwrap(),
                waggledance_core::Config::default(),
            )
        };
        let engine = open();
        let stamp = at(90 * 24, now);
        let ids: Vec<String> = (0..9).map(|i| format!("old-{i}")).collect();
        let mut panes = HashMap::new();
        for (i, id) in ids.iter().enumerate() {
            let pane = format!("paseo:gone-{i}");
            let mut r = run(id, &pane, "working", &stamp);
            r.project_id = if i == 0 { "beehive" } else { "goglbe-tools" }.into();
            engine.insert_run(&r, None).unwrap();
            panes.insert(pane, Some(false));
        }
        let live = Fake(panes);
        let count = |engine: &Engine, id: &str| engine.run_transitions(id).unwrap().len();
        let applied_lost = |engine: &Engine, id: &str| {
            engine
                .run_transitions(id)
                .unwrap()
                .iter()
                .filter(|t| t.applied && t.to_status == "lost")
                .count()
        };
        let before: Vec<usize> = ids.iter().map(|id| count(&engine, id)).collect();

        let dry = reconcile(&engine, &live, None, false, now).await.unwrap();
        assert_eq!(dry["closed"], 0);
        let rows = dry["runs"].as_array().unwrap();
        assert_eq!(rows.len(), 9);
        assert!(rows.iter().all(|r| r["verdict"] == "close_lost"));
        assert!(rows.iter().all(|r| r.get("result").is_none()));
        for (id, n) in ids.iter().zip(&before) {
            assert_eq!(engine.get_run(id).unwrap().unwrap().status, "working");
            assert_eq!(count(&engine, id), *n);
        }

        let out = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(out["closed"], 9);
        assert_eq!(out["runs"].as_array().unwrap().len(), 9);
        for id in &ids {
            assert_eq!(engine.get_run(id).unwrap().unwrap().status, "lost");
            assert_eq!(applied_lost(&engine, id), 1);
            let last = engine.run_transitions(id).unwrap().pop().unwrap();
            assert_eq!(last.actor, ACTOR);
            assert_eq!(last.reason.as_deref(), Some(REASON));
            assert!(last.applied);
        }
        let closed_counts: Vec<usize> = ids.iter().map(|id| count(&engine, id)).collect();
        drop(engine);

        let engine = open();
        for (id, n) in ids.iter().zip(&closed_counts) {
            assert_eq!(engine.get_run(id).unwrap().unwrap().status, "lost");
            assert_eq!(count(&engine, id), *n);
        }

        let again = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(again["closed"], 0);
        assert_eq!(again["runs"].as_array().unwrap().len(), 0);
        for id in &ids {
            assert_eq!(engine.requeue_run(id).unwrap(), Requeue::NotWorking);
            assert_eq!(engine.get_run(id).unwrap().unwrap().status, "lost");
        }
        for (id, n) in ids.iter().zip(&closed_counts) {
            assert_eq!(count(&engine, id), *n);
            assert_eq!(applied_lost(&engine, id), 1);
        }

        let late = engine
            .finish_run(
                &ids[0],
                "done",
                &now_rfc3339(),
                Some("late"),
                None,
                "delivery",
                None,
            )
            .unwrap();
        assert!(matches!(late, StatusWrite::Refused { .. }));
        assert_eq!(engine.get_run(&ids[0]).unwrap().unwrap().status, "lost");
        assert_eq!(applied_lost(&engine, &ids[0]), 1);
        assert!(engine
            .run_transitions(&ids[0])
            .unwrap()
            .iter()
            .all(|t| !t.applied || t.to_status != "done"));
        assert_eq!(stale_count(&engine, now).unwrap(), 0);
    }

    #[tokio::test]
    async fn mixed_liveness_runs_hold_steady_across_two_reopens_and_three_applies() {
        let now = OffsetDateTime::now_utc();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("wg21t.db");
        let open = || {
            Engine::new(
                SqliteStore::open(&db).unwrap(),
                waggledance_core::Config::default(),
            )
        };
        let liveness: [Option<bool>; 9] = [
            Some(false),
            None,
            Some(false),
            Some(true),
            Some(false),
            None,
            Some(false),
            Some(false),
            Some(false),
        ];
        let stamp = at(24 * 90, now);
        let engine = open();
        let mut panes = HashMap::new();
        let ids: Vec<String> = (0..9).map(|i| format!("aged-{i}")).collect();
        for (i, id) in ids.iter().enumerate() {
            let pane = format!("pane-{i}");
            engine
                .insert_run(&run(id, &pane, "working", &stamp), None)
                .unwrap();
            if let Some(alive) = liveness[i] {
                panes.insert(pane, Some(alive));
            }
        }
        let live = Fake(panes);
        let snapshot = |engine: &Engine| -> Vec<(String, usize, usize)> {
            ids.iter()
                .map(|id| {
                    let t = engine.run_transitions(id).unwrap();
                    (
                        engine.get_run(id).unwrap().unwrap().status,
                        t.len(),
                        t.iter().filter(|t| t.applied).count(),
                    )
                })
                .collect()
        };

        let first = reconcile(&engine, &live, None, true, now).await.unwrap();
        assert_eq!(first["closed"], 6);
        let baseline = snapshot(&engine);
        for (i, (status, total, applied)) in baseline.iter().enumerate() {
            if liveness[i] == Some(false) {
                assert_eq!(status, "lost");
                assert_eq!((*total, *applied), (1, 1));
            } else {
                assert_eq!(status, "working");
                assert_eq!((*total, *applied), (0, 0));
            }
        }
        drop(engine);

        for _ in 0..2 {
            let engine = open();
            assert_eq!(snapshot(&engine), baseline);
            let again = reconcile(&engine, &live, None, true, now).await.unwrap();
            assert_eq!(again["closed"], 0);
            let rows = again["runs"].as_array().unwrap();
            assert_eq!(rows.len(), 3);
            assert!(rows.iter().all(|r| r.get("result").is_none()));
            assert_eq!(snapshot(&engine), baseline);
        }

        let engine = open();
        let closed = &ids[0];
        let cross = engine
            .update_run_status(closed, "done", &now_rfc3339(), None, None, "tester", None)
            .unwrap();
        assert_eq!(
            cross,
            StatusWrite::Refused {
                current: "lost".into()
            }
        );
        let refused = engine.run_transitions(closed).unwrap().pop().unwrap();
        assert!(!refused.applied);
        assert_eq!(refused.to_status, "done");
        let after_refusal = snapshot(&engine);
        assert_eq!(after_refusal[0], ("lost".to_string(), 2, 1));
        assert_eq!(&after_refusal[1..], &baseline[1..]);

        let repeat = engine
            .update_run_status(closed, "lost", &now_rfc3339(), None, None, "tester", None)
            .unwrap();
        assert_eq!(repeat, StatusWrite::Applied);
        let after_repeat = snapshot(&engine);
        assert_eq!(after_repeat[0], ("lost".to_string(), 3, 2));
        assert_ne!(after_repeat, after_refusal);
    }
}

use std::collections::BTreeMap;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use waggledance_core::repository::ReportRun;
use waggledance_core::Engine;

pub const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 3650;
const STALE_AFTER_HOURS: i64 = 24;
const OPEN: [&str; 3] = ["queued", "working", "blocked"];

#[derive(Default)]
struct Tally {
    runs: u64,
    verified: u64,
    unverified: u64,
    no_verdict: u64,
    rejected: u64,
    lost: u64,
    timeout: u64,
    stale: u64,
    redo: u64,
    waits: Vec<i64>,
    cost: Option<f64>,
    cost_unknown_runs: u64,
    providers: BTreeMap<String, u64>,
    fallbacks: u64,
}

impl Tally {
    fn add(&mut self, run: &ReportRun, now: OffsetDateTime) {
        self.runs += 1;
        match run.verification.as_deref() {
            Some("verified") => self.verified += 1,
            Some("rejected") => self.rejected += 1,
            Some(_) => self.unverified += 1,
            None => self.no_verdict += 1,
        }
        match run.status.as_str() {
            "lost" => self.lost += 1,
            "timeout" => self.timeout += 1,
            _ => {}
        }
        if is_stale(run, now) {
            self.stale += 1;
        }
        if run.follow_up_of.is_some() || run.attempts > 1 {
            self.redo += 1;
        }
        if let Some(wait) = blocked_seconds(run, now) {
            self.waits.push(wait);
        }
        *self
            .providers
            .entry(run.provider.clone().unwrap_or_else(|| "unrouted".into()))
            .or_default() += 1;
        if run.fallback_reason.is_some() {
            self.fallbacks += 1;
        }
        match run.cost {
            Some(cost) => self.cost = Some(self.cost.unwrap_or(0.0) + cost),
            None if run.sent && !OPEN.contains(&run.status.as_str()) => self.cost_unknown_runs += 1,
            None => {}
        }
    }

    fn json(&self) -> Value {
        let human_wait = if self.waits.is_empty() {
            json!("unknown")
        } else {
            let mut sorted = self.waits.clone();
            sorted.sort_unstable();
            let mid = sorted.len() / 2;
            let median = if sorted.len() % 2 == 1 {
                sorted[mid]
            } else {
                (sorted[mid - 1] + sorted[mid]) / 2
            };
            json!({
                "runs": sorted.len(),
                "sum_seconds": sorted.iter().sum::<i64>(),
                "median_seconds": median
            })
        };
        let cost = self.cost.map_or(json!("unknown"), |c| json!(c));
        let cost_per_verified = if self.verified == 0 {
            json!("undetermined")
        } else {
            self.cost
                .map_or(json!("unknown"), |c| json!(c / self.verified as f64))
        };
        json!({
            "runs": self.runs,
            "verified": self.verified,
            "unverified": self.unverified,
            "no_verdict": self.no_verdict,
            "rejected": self.rejected,
            "lost": self.lost,
            "timeout": self.timeout,
            "stale": self.stale,
            "redo": self.redo,
            "human_wait": human_wait,
            "cost": cost,
            "cost_unknown_runs": self.cost_unknown_runs,
            "cost_per_verified": cost_per_verified,
            "providers": self.providers,
            "fallbacks": self.fallbacks
        })
    }
}

fn parse(at: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339).ok()
}

fn is_stale(run: &ReportRun, now: OffsetDateTime) -> bool {
    if !OPEN.contains(&run.status.as_str()) {
        return false;
    }
    let last = [Some(run.updated_at.as_str()), run.last_signal_at.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(parse)
        .max();
    last.is_some_and(|at| now - at > Duration::hours(STALE_AFTER_HOURS))
}

fn blocked_seconds(run: &ReportRun, now: OffsetDateTime) -> Option<i64> {
    let mut since: Option<OffsetDateTime> = None;
    let mut total = 0;
    let mut seen = false;
    for (at, to) in &run.transitions {
        let Some(at) = parse(at) else { continue };
        match (to == "blocked", since) {
            (true, None) => {
                since = Some(at);
                seen = true;
            }
            (false, Some(start)) => {
                total += (at - start).whole_seconds().max(0);
                since = None;
            }
            _ => {}
        }
    }
    if let Some(start) = since {
        total += (now - start).whole_seconds().max(0);
    }
    seen.then_some(total)
}

pub fn aggregate(rows: &[ReportRun], now: OffsetDateTime, days: i64) -> Value {
    let mut total = Tally::default();
    let mut per_project: BTreeMap<&str, Tally> = BTreeMap::new();
    for run in rows {
        total.add(run, now);
        per_project
            .entry(run.project_id.as_str())
            .or_default()
            .add(run, now);
    }
    let projects: Vec<Value> = per_project
        .into_iter()
        .map(|(id, tally)| {
            let mut row = tally.json();
            row["project_id"] = json!(id);
            row
        })
        .collect();
    json!({
        "days": days,
        "rules": {
            "window": "runs created or updated in the window, plus every open run",
            "verified": "latest stored bee result verdict; unverified means a stored verdict fell short, a run with no stored verdict counts as no_verdict and is not a failure",
            "stale": "open run (queued, working, blocked) whose latest of last_signal_at and updated_at is older than 24h",
            "redo": "run with follow_up_of set, or attempts greater than 1",
            "human_wait": "time between an applied transition into blocked and the next applied transition out, an open block counts to now; median is over runs that were ever blocked, rounded down",
            "cost": "sum of the per-run cost stored from the run's own pi or opencode transcript; unknown when no run has one",
            "cost_unknown_runs": "ended runs sent to a runner whose cost is unknown, so a partial sum is never read as complete",
            "providers": "runs per provider that started the leader; a run that never started one counts as unrouted",
            "fallbacks": "runs whose leader started on a later provider of the [routing] policy, or exhausted it; the baseline is zero"
        },
        "projects": projects,
        "total": total.json()
    })
}

pub fn build(engine: &Engine, days: i64, now: OffsetDateTime) -> Result<Value> {
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(anyhow!("--days must be between 1 and {MAX_DAYS}"));
    }
    let since = (now - Duration::days(days)).format(&Rfc3339)?;
    let rows = engine.store.report_rows(&since)?;
    Ok(aggregate(&rows, now, days))
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::{Project, Run, RunResultRow};
    use waggledance_core::{Config, SqliteStore};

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

    fn seed(engine: &Engine, id: &str, project: &str, created: &str, follow_up: Option<&str>) {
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
            .insert_leader_run(
                &run,
                None,
                None,
                None,
                follow_up,
                false,
                &Default::default(),
            )
            .unwrap();
    }

    fn move_to(engine: &Engine, id: &str, status: &str, when: &str) {
        engine
            .store
            .update_run_status(id, status, when, None, None, "test", None)
            .unwrap();
    }

    fn verdict(engine: &Engine, id: &str, project: &str, verification: &str) {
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
                reasons: "[]".into(),
                bee_claim: None,
                received_at: "2026-12-17T00:00:00Z".into(),
                late: false,
            })
            .unwrap();
    }

    fn fixture() -> Engine {
        let engine = engine();
        seed(&engine, "a1", "alpha", "2026-12-15T00:00:00Z", None);
        move_to(&engine, "a1", "blocked", "2026-12-15T01:00:00Z");
        move_to(&engine, "a1", "working", "2026-12-15T01:10:00Z");
        move_to(&engine, "a1", "done", "2026-12-15T02:00:00Z");
        verdict(&engine, "a1", "alpha", "verified");

        seed(&engine, "a2", "alpha", "2026-12-15T03:00:00Z", Some("a1"));
        move_to(&engine, "a2", "blocked", "2026-12-15T04:00:00Z");
        move_to(&engine, "a2", "working", "2026-12-15T04:30:00Z");
        move_to(&engine, "a2", "done", "2026-12-15T05:00:00Z");
        verdict(&engine, "a2", "alpha", "rejected");

        seed(&engine, "a3", "alpha", "2026-12-16T00:00:00Z", None);
        move_to(&engine, "a3", "lost", "2026-12-16T01:00:00Z");

        seed(&engine, "a4", "alpha", "2026-12-17T00:00:00Z", None);
        move_to(&engine, "a4", "done", "2026-12-17T01:00:00Z");

        seed(&engine, "b1", "beta", "2026-12-14T00:00:00Z", None);
        move_to(&engine, "b1", "timeout", "2026-12-14T01:00:00Z");

        seed(&engine, "b2", "beta", "2026-12-16T00:00:00Z", None);
        engine.store.requeue_run("b2").unwrap();
        move_to(&engine, "b2", "working", "2026-12-16T00:10:00Z");
        engine.store.requeue_run("b2").unwrap();
        move_to(&engine, "b2", "working", "2026-12-16T00:30:00Z");

        seed(&engine, "b3", "beta", "2026-12-18T10:00:00Z", None);
        move_to(&engine, "b3", "blocked", "2026-12-18T11:00:00Z");

        seed(&engine, "old", "beta", "2026-09-20T00:00:00Z", None);
        engine
            .store
            .touch_run_signal("old", "2026-09-20T00:00:00Z")
            .unwrap();
        engine
    }

    fn report(engine: &Engine) -> Value {
        build(engine, 7, at("2026-12-18T12:00:00Z")).unwrap()
    }

    fn project<'a>(report: &'a Value, id: &str) -> &'a Value {
        report["projects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["project_id"] == id)
            .unwrap()
    }

    #[test]
    fn numbers_match_the_seeded_fixture() {
        let engine = fixture();
        let report = report(&engine);
        let alpha = project(&report, "alpha");
        assert_eq!(alpha["runs"], 4);
        assert_eq!(alpha["verified"], 1);
        assert_eq!(alpha["rejected"], 1);
        assert_eq!(alpha["unverified"], 0);
        assert_eq!(alpha["no_verdict"], 2);
        assert_eq!(alpha["lost"], 1);
        assert_eq!(alpha["timeout"], 0);
        assert_eq!(alpha["stale"], 0);
        assert_eq!(alpha["redo"], 1);
        assert_eq!(
            alpha["human_wait"],
            json!({ "runs": 2, "sum_seconds": 2400, "median_seconds": 1200 })
        );

        let beta = project(&report, "beta");
        assert_eq!(beta["runs"], 4);
        assert_eq!(beta["verified"], 0);
        assert_eq!(beta["unverified"], 0);
        assert_eq!(beta["no_verdict"], 4);
        assert_eq!(beta["lost"], 0);
        assert_eq!(beta["timeout"], 1);
        assert_eq!(beta["stale"], 2);
        assert_eq!(beta["redo"], 1);
        assert_eq!(
            beta["human_wait"],
            json!({ "runs": 1, "sum_seconds": 3600, "median_seconds": 3600 })
        );

        let total = &report["total"];
        assert_eq!(total["runs"], 8);
        assert_eq!(total["verified"], 1);
        assert_eq!(total["unverified"], 0);
        assert_eq!(total["no_verdict"], 6);
        assert_eq!(total["rejected"], 1);
        assert_eq!(total["lost"], 1);
        assert_eq!(total["timeout"], 1);
        assert_eq!(total["stale"], 2);
        assert_eq!(total["redo"], 2);
        assert_eq!(
            total["human_wait"],
            json!({ "runs": 3, "sum_seconds": 6000, "median_seconds": 1800 })
        );
        assert_eq!(report["days"], 7);
    }

    #[test]
    fn a_run_outside_the_window_is_left_out_unless_it_is_still_open() {
        let engine = fixture();
        seed(&engine, "ancient", "beta", "2026-09-01T00:00:00Z", None);
        move_to(&engine, "ancient", "done", "2026-09-01T01:00:00Z");
        let report = report(&engine);
        assert_eq!(report["total"]["runs"], 8);
    }

    #[test]
    fn missing_cost_prints_unknown_and_never_zero() {
        let engine = fixture();
        let report = report(&engine);
        assert_eq!(report["total"]["cost"], "unknown");
        assert_eq!(project(&report, "alpha")["cost"], "unknown");
        assert_eq!(project(&report, "alpha")["cost_per_verified"], "unknown");
    }

    #[test]
    fn a_partial_cost_sum_names_how_many_ended_runs_are_unknown() {
        let engine = fixture();
        let ended = engine
            .store
            .report_rows("2026-12-01T00:00:00Z")
            .unwrap()
            .iter()
            .filter(|r| r.sent && !OPEN.contains(&r.status.as_str()))
            .count() as u64;
        assert!(ended > 2);
        assert_eq!(report(&engine)["total"]["cost_unknown_runs"], ended);
        engine
            .store
            .record_run_cost("a1", "pi:s1", 1, 2, Some(1.0))
            .unwrap();
        engine
            .store
            .record_run_cost("a2", "pi:s2", 1, 2, Some(0.5))
            .unwrap();
        let report = report(&engine);
        assert_eq!(report["total"]["cost"], 1.5);
        assert_eq!(report["total"]["cost_unknown_runs"], ended - 2);
        assert_eq!(project(&report, "alpha")["cost"], 1.5);
        assert_eq!(project(&report, "beta")["cost"], "unknown");
    }

    #[test]
    fn cost_per_verified_is_undetermined_when_nothing_is_verified() {
        let engine = fixture();
        let report = report(&engine);
        assert_eq!(
            project(&report, "beta")["cost_per_verified"],
            "undetermined"
        );
        let rows = engine.store.report_rows("2026-12-01T00:00:00Z").unwrap();
        let now = at("2026-12-18T12:00:00Z");
        let with_cost: Vec<ReportRun> = rows
            .into_iter()
            .map(|mut r| {
                r.cost = Some(1.5);
                r
            })
            .collect();
        let report = aggregate(&with_cost, now, 7);
        assert_eq!(report["total"]["cost"], 12.0);
        assert_eq!(report["total"]["cost_per_verified"], 12.0);
        assert_eq!(project(&report, "beta")["cost"], 6.0);
        assert_eq!(
            project(&report, "beta")["cost_per_verified"],
            "undetermined"
        );
    }

    #[test]
    fn human_wait_is_unknown_when_no_run_was_ever_blocked() {
        let engine = engine();
        seed(&engine, "x", "alpha", "2026-12-17T00:00:00Z", None);
        move_to(&engine, "x", "done", "2026-12-17T01:00:00Z");
        let report = report(&engine);
        assert_eq!(report["total"]["human_wait"], "unknown");
    }

    #[test]
    fn days_outside_the_range_are_refused() {
        let engine = engine();
        for days in [0, -1, MAX_DAYS + 1] {
            assert!(build(&engine, days, at("2026-12-18T12:00:00Z")).is_err());
        }
    }

    fn keys(value: &Value) -> Vec<&str> {
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn a_finished_run_from_before_the_window_is_excluded() {
        let engine = engine();
        seed(&engine, "inside", "alpha", "2026-12-17T00:00:00Z", None);
        move_to(&engine, "inside", "done", "2026-12-17T01:00:00Z");
        seed(&engine, "outside", "beta", "2026-12-01T00:00:00Z", None);
        move_to(&engine, "outside", "lost", "2026-12-01T01:00:00Z");
        let report = report(&engine);
        assert_eq!(report["total"]["runs"], 1);
        assert_eq!(report["total"]["lost"], 0);
        let ids: Vec<&Value> = report["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| &p["project_id"])
            .collect();
        assert_eq!(ids, vec![&json!("alpha")]);
    }

    #[test]
    fn stale_counts_only_open_runs_silent_for_more_than_a_day() {
        let engine = engine();
        seed(
            &engine,
            "silent-working",
            "alpha",
            "2026-12-17T10:00:00Z",
            None,
        );
        seed(
            &engine,
            "silent-queued",
            "alpha",
            "2026-12-17T11:00:00Z",
            None,
        );
        engine.store.requeue_run("silent-queued").unwrap();
        engine
            .store
            .touch_run_signal("silent-queued", "2026-12-17T11:00:00Z")
            .unwrap();
        seed(
            &engine,
            "silent-blocked",
            "alpha",
            "2026-12-16T00:00:00Z",
            None,
        );
        move_to(&engine, "silent-blocked", "blocked", "2026-12-17T08:00:00Z");
        seed(&engine, "recent", "alpha", "2026-12-17T13:00:00Z", None);
        seed(&engine, "signalled", "alpha", "2026-12-16T00:00:00Z", None);
        engine
            .store
            .touch_run_signal("signalled", "2026-12-18T09:00:00Z")
            .unwrap();
        seed(&engine, "finished", "alpha", "2026-12-15T00:00:00Z", None);
        move_to(&engine, "finished", "done", "2026-12-15T01:00:00Z");
        seed(&engine, "dropped", "alpha", "2026-12-15T00:00:00Z", None);
        move_to(&engine, "dropped", "lost", "2026-12-15T01:00:00Z");
        let report = report(&engine);
        assert_eq!(report["total"]["runs"], 7);
        assert_eq!(report["total"]["stale"], 3);
    }

    #[test]
    fn cost_per_verified_is_undetermined_when_verified_is_zero_even_with_cost() {
        let engine = engine();
        seed(&engine, "r", "alpha", "2026-12-17T00:00:00Z", None);
        move_to(&engine, "r", "done", "2026-12-17T01:00:00Z");
        verdict(&engine, "r", "alpha", "rejected");
        seed(&engine, "u", "alpha", "2026-12-17T02:00:00Z", None);
        move_to(&engine, "u", "done", "2026-12-17T03:00:00Z");
        verdict(&engine, "u", "alpha", "unverified");
        let report = report(&engine);
        assert_eq!(report["total"]["verified"], 0);
        assert_eq!(report["total"]["unverified"], 1);
        assert_eq!(report["total"]["no_verdict"], 0);
        assert_eq!(report["total"]["cost_per_verified"], "undetermined");
        let now = at("2026-12-18T12:00:00Z");
        let mut rows = engine.store.report_rows("2026-12-11T12:00:00Z").unwrap();
        for row in &mut rows {
            row.cost = Some(2.0);
        }
        let report = aggregate(&rows, now, 7);
        assert_eq!(report["total"]["cost"], 4.0);
        assert_eq!(report["total"]["cost_per_verified"], "undetermined");
    }

    #[test]
    fn no_usage_rows_give_unknown_cost_not_zero() {
        let engine = engine();
        seed(&engine, "v", "alpha", "2026-12-17T00:00:00Z", None);
        move_to(&engine, "v", "done", "2026-12-17T01:00:00Z");
        verdict(&engine, "v", "alpha", "verified");
        let report = report(&engine);
        assert_eq!(report["total"]["verified"], 1);
        for scope in [&report["total"], project(&report, "alpha")] {
            assert_eq!(scope["cost"], "unknown");
            assert_eq!(scope["cost_per_verified"], "unknown");
        }
        assert_eq!(
            aggregate(&[], at("2026-12-18T12:00:00Z"), 7)["total"]["cost"],
            "unknown"
        );
    }

    #[test]
    fn a_blocked_working_done_run_adds_only_its_blocked_span_to_human_wait() {
        let engine = engine();
        seed(&engine, "w", "alpha", "2026-12-17T09:00:00Z", None);
        move_to(&engine, "w", "blocked", "2026-12-17T10:00:00Z");
        move_to(&engine, "w", "working", "2026-12-17T10:45:00Z");
        move_to(&engine, "w", "done", "2026-12-17T11:30:00Z");
        let report = report(&engine);
        assert_eq!(
            report["total"]["human_wait"],
            json!({ "runs": 1, "sum_seconds": 2700, "median_seconds": 2700 })
        );
    }

    #[test]
    fn one_day_narrows_the_window() {
        let engine = engine();
        seed(&engine, "today", "alpha", "2026-12-18T06:00:00Z", None);
        move_to(&engine, "today", "done", "2026-12-18T07:00:00Z");
        seed(&engine, "earlier", "beta", "2026-12-15T00:00:00Z", None);
        move_to(&engine, "earlier", "done", "2026-12-15T01:00:00Z");
        let now = at("2026-12-18T12:00:00Z");
        let week = build(&engine, 7, now).unwrap();
        let day = build(&engine, 1, now).unwrap();
        assert_eq!(week["total"]["runs"], 2);
        assert_eq!(day["total"]["runs"], 1);
        assert_eq!(day["days"], 1);
        assert_eq!(day["projects"].as_array().unwrap().len(), 1);
        assert_eq!(day["projects"][0]["project_id"], "alpha");
    }

    #[test]
    fn runs_per_provider_and_fallbacks_are_counted_against_a_zero_baseline() {
        let engine = fixture();
        let before = report(&engine);
        assert_eq!(before["total"]["fallbacks"], 0);
        assert_eq!(before["total"]["providers"], json!({ "unrouted": 8 }));
        engine.set_run_route("a1", "claude", None).unwrap();
        engine
            .set_run_route("a2", "codex", Some("claude failed; fell back to codex"))
            .unwrap();
        engine.set_run_route("b1", "claude", None).unwrap();
        let after = report(&engine);
        assert_eq!(after["total"]["fallbacks"], 1);
        assert_eq!(
            after["total"]["providers"],
            json!({ "claude": 2, "codex": 1, "unrouted": 5 })
        );
        assert_eq!(project(&after, "alpha")["fallbacks"], 1);
        assert_eq!(project(&after, "beta")["fallbacks"], 0);
    }

    #[test]
    fn json_output_keys_are_stable() {
        let engine = fixture();
        let report = report(&engine);
        assert_eq!(keys(&report), ["days", "projects", "rules", "total"]);
        let tally = [
            "cost",
            "cost_per_verified",
            "cost_unknown_runs",
            "fallbacks",
            "human_wait",
            "lost",
            "no_verdict",
            "providers",
            "redo",
            "rejected",
            "runs",
            "stale",
            "timeout",
            "unverified",
            "verified",
        ];
        assert_eq!(keys(&report["total"]), tally);
        let mut with_id = tally.to_vec();
        with_id.push("project_id");
        with_id.sort_unstable();
        for row in report["projects"].as_array().unwrap() {
            assert_eq!(keys(row), with_id);
        }
        assert_eq!(
            keys(&report["rules"]),
            [
                "cost",
                "cost_unknown_runs",
                "fallbacks",
                "human_wait",
                "providers",
                "redo",
                "stale",
                "verified",
                "window"
            ]
        );
        assert_eq!(
            keys(&report["total"]["human_wait"]),
            ["median_seconds", "runs", "sum_seconds"]
        );
    }
}

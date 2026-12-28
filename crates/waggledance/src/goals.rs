use std::collections::BTreeSet;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use waggledance_core::domain::{Goal, GoalArtifact};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::Engine;

#[derive(Debug, PartialEq, Eq)]
pub enum GoalVerdict {
    Verified,
    NoVerdict(Vec<String>),
    Unverified(Vec<String>),
}

impl GoalVerdict {
    pub fn name(&self) -> &'static str {
        match self {
            GoalVerdict::Verified => "verified",
            GoalVerdict::NoVerdict(_) => crate::verification::NO_VERDICT,
            GoalVerdict::Unverified(_) => "unverified",
        }
    }

    pub fn reasons(&self) -> &[String] {
        match self {
            GoalVerdict::Verified => &[],
            GoalVerdict::NoVerdict(reasons) | GoalVerdict::Unverified(reasons) => reasons,
        }
    }
}

pub fn evaluate(goal: &Goal, run_verification: impl Fn(&str) -> String) -> GoalVerdict {
    let mut reasons = Vec::new();
    let mut without_verdict = Vec::new();
    for task in goal.tasks.iter().filter(|t| t.required) {
        let label = format!("{}:{}", task.project_id, task.task_id);
        match &task.run_id {
            None => reasons.push(format!("task {label} has no run attached")),
            Some(run) => {
                let state = run_verification(run);
                if state == crate::verification::NO_VERDICT {
                    without_verdict.push(format!(
                        "task {label} run {run} is done with no bee verdict"
                    ));
                } else if state != "verified" {
                    reasons.push(format!("task {label} run {run} is {state}"));
                }
            }
        }
    }
    if !goal.required_artifacts.is_empty() {
        let subjects: BTreeSet<&str> = goal.artifacts.iter().map(|a| a.subject.as_str()).collect();
        let missing_for = |subject: &str| -> Vec<&str> {
            goal.required_artifacts
                .iter()
                .map(String::as_str)
                .filter(|kind| {
                    !goal
                        .artifacts
                        .iter()
                        .any(|a| a.subject == subject && a.kind == *kind)
                })
                .collect()
        };
        let complete = subjects.iter().any(|s| missing_for(s).is_empty());
        if !complete {
            if subjects.is_empty() {
                for kind in &goal.required_artifacts {
                    reasons.push(format!("no artifact {kind} recorded for any subject"));
                }
            }
            for subject in &subjects {
                reasons.push(format!(
                    "subject {subject} is missing {}",
                    missing_for(subject).join(", ")
                ));
            }
        }
    }
    if !reasons.is_empty() {
        GoalVerdict::Unverified(reasons)
    } else if !without_verdict.is_empty() {
        GoalVerdict::NoVerdict(without_verdict)
    } else {
        GoalVerdict::Verified
    }
}

fn load(engine: &Engine, id: &str) -> Result<Goal> {
    engine
        .get_goal(id)?
        .ok_or_else(|| anyhow!("no such goal: {id}"))
}

fn run_state(engine: &Engine, run: &str) -> Result<String> {
    let verification = crate::verification::facts(engine, run)?.verification;
    if verification != crate::verification::NO_VERDICT {
        return Ok(verification);
    }
    Ok(match engine.get_run(run)? {
        Some(run) if run.status == "done" => verification,
        Some(run) => run.status,
        None => "missing".to_string(),
    })
}

pub fn show(engine: &Engine, id: &str) -> Result<Value> {
    let goal = load(engine, id)?;
    let verdict = evaluate(&goal, |run| {
        run_state(engine, run).unwrap_or_else(|_| "unverified".to_string())
    });
    Ok(json!({
        "goal_id": goal.id,
        "title": goal.title,
        "created_at": goal.created_at,
        "verification": verdict.name(),
        "reasons": verdict.reasons(),
        "tasks": goal.tasks,
        "required_artifacts": goal.required_artifacts,
        "artifacts": goal.artifacts,
    }))
}

pub fn parse_task(spec: &str) -> Result<(String, String)> {
    match spec.split_once(':') {
        Some((project, task)) if !project.is_empty() && !task.is_empty() => {
            Ok((project.to_string(), task.to_string()))
        }
        _ => Err(anyhow!("task {spec:?} must be project:task_id")),
    }
}

pub fn create(
    engine: &Engine,
    id: &str,
    title: &str,
    tasks: &[String],
    required_artifacts: &[String],
) -> Result<Value> {
    let parsed = tasks
        .iter()
        .map(|t| parse_task(t))
        .collect::<Result<Vec<_>>>()?;
    engine.create_goal(id, title, &parsed, required_artifacts)?;
    show(engine, id)
}

pub fn attach(engine: &Engine, id: &str, project: &str, task: &str, run: &str) -> Result<Value> {
    let run = crate::verification::resolve_run(engine, run)?;
    if let Some(request) = crate::verification::stored_request(engine, &run)? {
        if request.goal_id != id || request.task_id != task {
            return Err(anyhow!(
                "run {} has a stored request for goal {} task {}, not goal {id} task {task}",
                run.id,
                request.goal_id,
                request.task_id
            ));
        }
    }
    engine.attach_goal_task(id, project, task, &run.id)?;
    show(engine, id)
}

pub fn artifact(
    engine: &Engine,
    id: &str,
    kind: &str,
    subject: &str,
    reference: &str,
    project: Option<&str>,
) -> Result<Value> {
    engine.record_goal_artifact(
        id,
        &GoalArtifact {
            kind: kind.to_string(),
            subject: subject.to_string(),
            project_id: project.map(str::to_string),
            reference: reference.to_string(),
            recorded_at: now_rfc3339(),
        },
    )?;
    show(engine, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::{GoalTask, Project, Run, RunResultRow};
    use waggledance_core::SqliteStore;

    const PROJECTS: [&str; 3] = ["recorder", "transcriber", "summarizer"];

    fn engine_with_runs(verified: &[bool; 3]) -> Engine {
        let engine = Engine::new(
            SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        for (i, project) in PROJECTS.iter().enumerate() {
            engine
                .store
                .upsert_project(&Project {
                    id: (*project).into(),
                    name: (*project).into(),
                    root_path: format!("/{project}").into(),
                    created_at: "2026-12-18T00:00:00Z".into(),
                    last_seen_at: "2026-12-18T00:00:00Z".into(),
                    orchestration_enabled: false,
                })
                .unwrap();
            let run_id = format!("run-{project}");
            engine
                .insert_run_with_request(
                    &Run {
                        id: run_id.clone(),
                        project_id: (*project).into(),
                        pane_id: "paseo:a".into(),
                        preset_label: None,
                        task: "t".into(),
                        baseline: String::new(),
                        marker: "m".into(),
                        status: "done".into(),
                        created_at: "2026-12-18T00:00:00Z".into(),
                        updated_at: "2026-12-18T00:00:00Z".into(),
                    },
                    None,
                    Some(&format!("req-{project}")),
                    None,
                )
                .unwrap();
            engine
                .insert_run_result(&RunResultRow {
                    run_id: Some(run_id),
                    request_id: Some(format!("req-{project}")),
                    project_id: (*project).into(),
                    schema: Some("bee.result/v1".into()),
                    digest: format!("digest-{project}"),
                    raw: "{}".into(),
                    verification: if verified[i] {
                        "verified"
                    } else {
                        "unverified"
                    }
                    .into(),
                    reasons: "[]".into(),
                    bee_claim: None,
                    received_at: "2026-12-18T01:00:00Z".into(),
                    late: false,
                })
                .unwrap();
        }
        engine
    }

    fn create_meeting_goal(engine: &Engine) {
        let tasks: Vec<String> = PROJECTS
            .iter()
            .map(|p| format!("{p}:meeting-job"))
            .collect();
        create(
            engine,
            "meeting-pipeline",
            "Meeting pipeline",
            &tasks,
            &["raw_transcript".to_string(), "summary".to_string()],
        )
        .unwrap();
    }

    fn attach_all(engine: &Engine) {
        for project in PROJECTS {
            attach(
                engine,
                "meeting-pipeline",
                project,
                "meeting-job",
                &format!("run-{project}"),
            )
            .unwrap();
        }
    }

    fn record(engine: &Engine, kind: &str, subject: &str) -> Value {
        artifact(
            engine,
            "meeting-pipeline",
            kind,
            subject,
            &format!("/artifacts/{subject}/{kind}"),
            None,
        )
        .unwrap()
    }

    fn reasons(value: &Value) -> Vec<String> {
        value["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap().to_string())
            .collect()
    }

    fn count(engine: &Engine, table: &str) -> i64 {
        engine
            .store
            .count_goal_rows(table)
            .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn a_missing_summary_for_meeting_m1_names_summary() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        let out = record(&engine, "raw_transcript", "m1");
        assert_eq!(out["verification"], "unverified");
        assert_eq!(reasons(&out), vec!["subject m1 is missing summary"]);
    }

    #[test]
    fn artifacts_of_different_meetings_do_not_complete_each_other() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        record(&engine, "raw_transcript", "m1");
        let out = record(&engine, "summary", "m2");
        assert_eq!(out["verification"], "unverified");
        assert_eq!(
            reasons(&out),
            vec![
                "subject m1 is missing summary",
                "subject m2 is missing raw_transcript"
            ]
        );
    }

    #[test]
    fn both_artifacts_for_m1_with_three_verified_projects_verify_the_goal() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        record(&engine, "raw_transcript", "m1");
        let out = record(&engine, "summary", "m1");
        assert_eq!(out["verification"], "verified");
        assert!(reasons(&out).is_empty());
    }

    #[test]
    fn a_complete_subject_verifies_even_beside_an_incomplete_one() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        record(&engine, "raw_transcript", "m2");
        record(&engine, "raw_transcript", "m1");
        let out = record(&engine, "summary", "m1");
        assert_eq!(out["verification"], "verified");
    }

    #[test]
    fn an_unverified_project_run_blocks_the_goal_even_with_all_artifacts() {
        let engine = engine_with_runs(&[true, false, true]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        record(&engine, "raw_transcript", "m1");
        let out = record(&engine, "summary", "m1");
        assert_eq!(out["verification"], "unverified");
        assert_eq!(
            reasons(&out),
            vec!["task transcriber:meeting-job run run-transcriber is unverified"]
        );
    }

    #[test]
    fn a_task_with_no_run_and_no_artifacts_lists_everything_missing() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        let out = show(&engine, "meeting-pipeline").unwrap();
        assert_eq!(out["verification"], "unverified");
        let listed = reasons(&out);
        assert_eq!(listed.len(), 5);
        assert!(listed.contains(&"task recorder:meeting-job has no run attached".to_string()));
        assert!(listed.contains(&"no artifact summary recorded for any subject".to_string()));
    }

    #[test]
    fn retrying_every_verb_with_the_same_keys_adds_no_row() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        create_meeting_goal(&engine);
        attach_all(&engine);
        attach_all(&engine);
        record(&engine, "raw_transcript", "m1");
        record(&engine, "raw_transcript", "m1");
        record(&engine, "summary", "m1");
        let out = record(&engine, "summary", "m1");
        assert_eq!(count(&engine, "goals"), 1);
        assert_eq!(count(&engine, "goal_tasks"), 3);
        assert_eq!(count(&engine, "goal_artifacts"), 2);
        assert_eq!(count(&engine, "goal_requirements"), 2);
        assert_eq!(out["verification"], "verified");
        assert_eq!(out["tasks"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn creating_again_keeps_the_first_title_and_attached_runs() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        attach_all(&engine);
        let tasks: Vec<String> = PROJECTS
            .iter()
            .map(|p| format!("{p}:meeting-job"))
            .collect();
        let out = create(&engine, "meeting-pipeline", "Other title", &tasks, &[]).unwrap();
        assert_eq!(out["title"], "Meeting pipeline");
        let goal = engine.get_goal("meeting-pipeline").unwrap().unwrap();
        assert!(goal.tasks.iter().all(|t: &GoalTask| t.run_id.is_some()));
    }

    #[test]
    fn attach_and_artifact_to_an_unknown_goal_are_refused() {
        let engine = engine_with_runs(&[true; 3]);
        let err = attach(&engine, "nope", "recorder", "t", "run-recorder").unwrap_err();
        assert!(err.to_string().contains("no such goal: nope"));
        let err = artifact(&engine, "nope", "summary", "m1", "r", None).unwrap_err();
        assert!(err.to_string().contains("no such goal: nope"));
        assert_eq!(count(&engine, "goal_artifacts"), 0);
    }

    #[test]
    fn attach_refuses_a_run_whose_stored_request_names_another_goal_or_task() {
        let engine = engine_with_runs(&[true; 3]);
        create_meeting_goal(&engine);
        crate::verification::author_request(
            &engine,
            "run-recorder",
            crate::verification::RequestSpec {
                goal_id: "meeting-pipeline".into(),
                task_id: "meeting-job".into(),
                event_id: "ev-1".into(),
                profile: "code".into(),
                criteria: vec!["C1".into()],
                expected_revision: None,
                ci_required: false,
                ci_checks: Vec::new(),
                depends_on: Vec::new(),
            },
        )
        .unwrap();
        let err = attach(
            &engine,
            "meeting-pipeline",
            "recorder",
            "other-job",
            "run-recorder",
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("stored request"), "{err}");
        let shown = show(&engine, "meeting-pipeline").unwrap();
        let recorder = shown["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["project_id"] == "recorder")
            .unwrap();
        assert!(recorder["run_id"].is_null(), "{recorder}");
        attach(
            &engine,
            "meeting-pipeline",
            "recorder",
            "meeting-job",
            "run-recorder",
        )
        .unwrap();
    }

    #[test]
    fn a_task_spec_needs_project_and_task() {
        assert!(parse_task("recorder").is_err());
        assert!(parse_task(":x").is_err());
        assert_eq!(
            parse_task("recorder:job:1").unwrap(),
            ("recorder".to_string(), "job:1".to_string())
        );
    }

    #[test]
    fn goal_verbs_round_trip_through_the_mcp_tool() {
        let engine = engine_with_runs(&[true; 3]);
        let call = |args: Value| {
            let resp = crate::mcp::call_tool_on(&engine, "waggledance_goal", args);
            assert_ne!(resp["result"]["isError"], true, "{resp}");
            resp["result"]["structuredContent"].clone()
        };
        call(json!({
            "action": "create", "goal_id": "g", "title": "t",
            "tasks": ["recorder:job"], "require_artifacts": ["summary"]
        }));
        call(json!({
            "action": "attach", "goal_id": "g", "project": "recorder",
            "task": "job", "run_id": "run-recorder"
        }));
        let out = call(json!({
            "action": "artifact", "goal_id": "g", "kind": "summary",
            "subject": "m1", "ref": "/s"
        }));
        assert_eq!(out["verification"], "verified");
        let resp = crate::mcp::call_tool_on(
            &engine,
            "waggledance_goal",
            json!({ "action": "show", "goal_id": "missing" }),
        );
        assert_eq!(resp["result"]["isError"], true);
    }
}

#[cfg(test)]
mod behaviour {
    use super::*;
    use waggledance_core::domain::{Project, Run, RunResultRow};
    use waggledance_core::SqliteStore;

    const GOAL: &str = "meeting";
    const STAGES: [&str; 3] = ["capture", "transcribe", "summarize"];

    fn engine(states: [&str; 3]) -> Engine {
        let engine = Engine::new(
            SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        for (stage, state) in STAGES.iter().zip(states) {
            engine
                .store
                .upsert_project(&Project {
                    id: (*stage).into(),
                    name: (*stage).into(),
                    root_path: format!("/p/{stage}").into(),
                    created_at: "2026-12-18T00:00:00Z".into(),
                    last_seen_at: "2026-12-18T00:00:00Z".into(),
                    orchestration_enabled: false,
                })
                .unwrap();
            let run_id = format!("r-{stage}");
            engine
                .insert_run_with_request(
                    &Run {
                        id: run_id.clone(),
                        project_id: (*stage).into(),
                        pane_id: "paseo:x".into(),
                        preset_label: None,
                        task: "job".into(),
                        baseline: String::new(),
                        marker: "mk".into(),
                        status: "done".into(),
                        created_at: "2026-12-18T00:00:00Z".into(),
                        updated_at: "2026-12-18T00:00:00Z".into(),
                    },
                    None,
                    Some(&format!("q-{stage}")),
                    None,
                )
                .unwrap();
            engine
                .insert_run_result(&RunResultRow {
                    run_id: Some(run_id),
                    request_id: Some(format!("q-{stage}")),
                    project_id: (*stage).into(),
                    schema: Some("bee.result/v1".into()),
                    digest: format!("d-{stage}"),
                    raw: "{}".into(),
                    verification: state.into(),
                    reasons: "[]".into(),
                    bee_claim: None,
                    received_at: "2026-12-18T02:00:00Z".into(),
                    late: false,
                })
                .unwrap();
        }
        engine
    }

    fn task_specs() -> Vec<String> {
        STAGES.iter().map(|s| format!("{s}:step")).collect()
    }

    fn kinds() -> Vec<String> {
        vec!["raw_transcript".into(), "summary".into()]
    }

    fn setup(states: [&str; 3], attach_runs: bool) -> Engine {
        let engine = engine(states);
        create(&engine, GOAL, "Meeting pipeline", &task_specs(), &kinds()).unwrap();
        if attach_runs {
            for stage in STAGES {
                attach(&engine, GOAL, stage, "step", &format!("r-{stage}")).unwrap();
            }
        }
        engine
    }

    fn put(engine: &Engine, kind: &str, subject: &str) -> Value {
        artifact(
            engine,
            GOAL,
            kind,
            subject,
            &format!("s3://{subject}/{kind}"),
            Some("summarize"),
        )
        .unwrap()
    }

    fn reasons_of(out: &Value) -> Vec<String> {
        out["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn three_verified_runs_with_only_a_transcript_stay_unverified() {
        let engine = setup(["verified"; 3], true);
        put(&engine, "raw_transcript", "mtg-7");
        let out = show(&engine, GOAL).unwrap();
        assert_eq!(out["verification"], "unverified");
        let reasons = reasons_of(&out);
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        assert!(reasons[0].contains("mtg-7") && reasons[0].contains("summary"));
        assert!(!reasons[0].contains("raw_transcript"));
    }

    #[test]
    fn a_transcript_and_a_summary_of_different_meetings_do_not_combine() {
        let engine = setup(["verified"; 3], true);
        put(&engine, "raw_transcript", "mtg-a");
        put(&engine, "summary", "mtg-b");
        let out = show(&engine, GOAL).unwrap();
        assert_eq!(out["verification"], "unverified");
        let reasons = reasons_of(&out);
        assert!(reasons
            .iter()
            .any(|r| r.contains("mtg-a") && r.contains("summary")));
        assert!(reasons
            .iter()
            .any(|r| r.contains("mtg-b") && r.contains("raw_transcript")));
        let out = put(&engine, "summary", "mtg-a");
        assert_eq!(out["verification"], "verified");
    }

    #[test]
    fn one_rejected_task_run_keeps_the_goal_unverified() {
        let engine = setup(["verified", "verified", "rejected"], true);
        put(&engine, "raw_transcript", "mtg-1");
        let out = put(&engine, "summary", "mtg-1");
        assert_eq!(out["verification"], "unverified");
        let reasons = reasons_of(&out);
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        assert!(reasons[0].contains("summarize:step") && reasons[0].contains("rejected"));
    }

    #[test]
    fn creating_the_same_goal_twice_changes_nothing() {
        let engine = setup(["verified"; 3], true);
        put(&engine, "raw_transcript", "mtg-1");
        let before = show(&engine, GOAL).unwrap();
        let again = create(&engine, GOAL, "Meeting pipeline", &task_specs(), &kinds()).unwrap();
        assert_eq!(before, again);
        assert_eq!(engine.store.count_goal_rows("goals").unwrap(), 1);
        assert_eq!(engine.store.count_goal_rows("goal_tasks").unwrap(), 3);
        assert_eq!(
            engine.store.count_goal_rows("goal_requirements").unwrap(),
            2
        );
        assert_eq!(engine.store.count_goal_rows("goal_artifacts").unwrap(), 1);
    }

    #[test]
    fn show_names_every_missing_task_and_artifact() {
        let engine = setup(["verified"; 3], false);
        let out = show(&engine, GOAL).unwrap();
        assert_eq!(out["verification"], "unverified");
        let reasons = reasons_of(&out);
        for stage in STAGES {
            let label = format!("{stage}:step");
            assert!(
                reasons.iter().any(|r| r.contains(&label)),
                "{label} not in {reasons:?}"
            );
        }
        for kind in kinds() {
            assert!(
                reasons.iter().any(|r| r.contains(&kind)),
                "{kind} not in {reasons:?}"
            );
        }
    }

    #[test]
    fn done_runs_without_a_verdict_leave_the_goal_no_verdict_not_unverified() {
        let engine = Engine::new(
            SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        engine
            .store
            .upsert_project(&Project {
                id: "p".into(),
                name: "p".into(),
                root_path: "/p".into(),
                created_at: "2026-12-18T00:00:00Z".into(),
                last_seen_at: "2026-12-18T00:00:00Z".into(),
                orchestration_enabled: false,
            })
            .unwrap();
        let run = Run {
            id: "r".into(),
            project_id: "p".into(),
            pane_id: "paseo:a".into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: "m".into(),
            status: "working".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated_at: "2026-12-18T00:00:00Z".into(),
        };
        engine.insert_run(&run, None).unwrap();
        create(&engine, "g", "Goal", &["p:k".to_string()], &[]).unwrap();
        let open = attach(&engine, "g", "p", "k", "r").unwrap();
        assert_eq!(open["verification"], "unverified");
        assert_eq!(reasons_of(&open), vec!["task p:k run r is working"]);
        engine
            .update_run_status(
                "r",
                "done",
                "2026-12-18T01:00:00Z",
                None,
                None,
                "test",
                None,
            )
            .unwrap();
        let done = show(&engine, "g").unwrap();
        assert_eq!(done["verification"], "no-verdict");
        assert_eq!(
            reasons_of(&done),
            vec!["task p:k run r is done with no bee verdict"]
        );
    }

    #[test]
    fn evaluate_alone_rejects_a_rejected_run_and_a_split_subject() {
        let goal = Goal {
            id: "g".into(),
            title: "t".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            tasks: vec![waggledance_core::domain::GoalTask {
                project_id: "p".into(),
                task_id: "k".into(),
                run_id: Some("r".into()),
                required: true,
            }],
            required_artifacts: kinds(),
            artifacts: [("raw_transcript", "a"), ("summary", "b")]
                .iter()
                .map(|(kind, subject)| GoalArtifact {
                    kind: (*kind).into(),
                    subject: (*subject).into(),
                    project_id: None,
                    reference: "x".into(),
                    recorded_at: "2026-12-18T00:00:00Z".into(),
                })
                .collect(),
        };
        let verdict = evaluate(&goal, |_| "rejected".to_string());
        assert_eq!(verdict.name(), "unverified");
        assert_eq!(verdict.reasons().len(), 3, "{:?}", verdict.reasons());
        assert_eq!(
            evaluate(&goal, |_| "verified".to_string()).reasons().len(),
            2
        );
    }
}

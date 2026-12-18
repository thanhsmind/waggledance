use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use waggledance_core::bee_result::{content_digest, evaluate_raw, Expectation, Verdict};
use waggledance_core::domain::{Run, RunAcceptance, RunResultRow};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::process::run_with_deadline;
use waggledance_core::Engine;

pub const BEE_RESULT_ARGV: [&str; 2] = ["result", "show"];
pub const LEGACY_REASON: &str = "legacy: no bee.result";
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const FETCH_CAP: usize = 1024 * 1024;
const TERMINAL: [&str; 4] = ["done", "lost", "dismissed", "timeout"];
const HUMAN: &str = "human";

pub fn valid_request_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

pub fn resolve_run(engine: &Engine, id: &str) -> Result<Run> {
    if let Some(run) = engine.get_run(id)? {
        return Ok(run);
    }
    engine
        .runs_for_corr(id)?
        .into_iter()
        .next()
        .map(|record| record.run)
        .ok_or_else(|| anyhow!("no such run: {id}"))
}

fn verdict_name(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Verified(_) => "verified",
        Verdict::Unverified(_) => "unverified",
        Verdict::Rejected(_) => "rejected",
    }
}

fn expectation(engine: &Engine, run: &Run, raw: &Value) -> Result<Expectation> {
    let stored = engine.run_expectation(&run.id)?;
    let required_criteria = match stored.criteria {
        Some(ids) => ids,
        None => raw
            .get("criteria")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.get("criterion_id").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    };
    Ok(Expectation {
        project: run.project_id.clone(),
        request_id: engine
            .run_request_id(&run.id)?
            .unwrap_or_else(|| run.id.clone()),
        expected_revision: stored.expected_revision,
        required_criteria,
    })
}

pub fn ingest(engine: &Engine, run_or_request: &str, raw_json: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let parsed: Value =
        serde_json::from_str(raw_json).map_err(|e| anyhow!("bee result is not valid JSON: {e}"))?;
    let exp = expectation(engine, &run, &parsed)?;
    let verdict = evaluate_raw(raw_json, &exp).map_err(|e| anyhow!("{e}"))?;
    let reasons = serde_json::to_value(verdict.reasons())?;
    let bee_claim = parsed
        .get("verification")
        .and_then(Value::as_str)
        .map(str::to_string);
    let late = TERMINAL.contains(&run.status.as_str());
    let row = RunResultRow {
        run_id: Some(run.id.clone()),
        request_id: Some(exp.request_id.clone()),
        project_id: run.project_id.clone(),
        schema: parsed
            .get("schema")
            .and_then(Value::as_str)
            .map(str::to_string),
        digest: content_digest(raw_json),
        raw: raw_json.to_string(),
        verification: verdict_name(&verdict).to_string(),
        reasons: reasons.to_string(),
        bee_claim: bee_claim.clone(),
        received_at: now_rfc3339(),
        late,
    };
    let inserted = engine.insert_run_result(&row)?;
    Ok(json!({
        "run_id": run.id,
        "run_state": run.status,
        "verification": row.verification,
        "reasons": reasons,
        "bee_claim": bee_claim,
        "duplicate": !inserted,
        "late": late,
    }))
}

pub fn fetch_from_bee(project_root: &Path, request_id: &str) -> Result<String> {
    if !valid_request_id(request_id) {
        return Err(anyhow!(
            "request id {request_id:?} is not [A-Za-z0-9._:-]{{1,128}}; refusing to fetch"
        ));
    }
    let bee = project_root.join(".bee").join("bin").join("bee");
    let mut cmd = std::process::Command::new(&bee);
    cmd.args(BEE_RESULT_ARGV)
        .args(["--request-id", request_id, "--json"])
        .current_dir(project_root);
    let out = run_with_deadline(&mut cmd, None, FETCH_TIMEOUT, FETCH_CAP)
        .map_err(|e| anyhow!("bee result fetch failed: {e:?}"))?;
    if !out.ok {
        return Err(anyhow!(
            "bee result fetch exited {:?}: {}",
            out.code,
            out.stderr.trim()
        ));
    }
    if out.truncated {
        return Err(anyhow!(
            "bee result fetch output exceeded {FETCH_CAP} bytes"
        ));
    }
    String::from_utf8(out.stdout).map_err(|_| anyhow!("bee result fetch output is not UTF-8"))
}

pub fn ingest_fetched(engine: &Engine, run_or_request: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let request_id = engine
        .run_request_id(&run.id)?
        .ok_or_else(|| anyhow!("run {} has no request id to fetch a bee result by", run.id))?;
    let project = engine
        .get_project(&run.project_id)?
        .ok_or_else(|| anyhow!("project not found: {}", run.project_id))?;
    let raw = fetch_from_bee(&project.root_path, &request_id)?;
    ingest(engine, &run.id, &raw)
}

pub fn ingest_file(engine: &Engine, run_or_request: &str, path: &Path) -> Result<Value> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| anyhow!("could not read {}: {e}", path.display()))?;
    ingest(engine, run_or_request, &raw)
}

pub struct Facts {
    pub verification: String,
    pub reasons: Value,
    pub acceptance: String,
}

pub fn facts(engine: &Engine, run_id: &str) -> Result<Facts> {
    let (verification, reasons) = match engine.latest_run_result(run_id)? {
        Some(row) => (
            row.verification,
            serde_json::from_str(&row.reasons).unwrap_or_else(|_| json!([])),
        ),
        None => ("unverified".to_string(), json!([LEGACY_REASON])),
    };
    let acceptance = match engine.run_acceptance(run_id)? {
        Some(row) if row.actor == HUMAN => row.state,
        _ => "pending".to_string(),
    };
    Ok(Facts {
        verification,
        reasons,
        acceptance,
    })
}

pub fn decorate(engine: &Engine, run: &Run, row: &mut Value) {
    let (verification, reasons, acceptance) = match facts(engine, &run.id) {
        Ok(f) => (f.verification, f.reasons, f.acceptance),
        Err(_) => (
            "unverified".into(),
            json!(["verification lookup failed"]),
            "pending".into(),
        ),
    };
    row["run_state"] = json!(run.status);
    row["verification"] = json!(verification);
    row["verification_reasons"] = reasons;
    row["acceptance"] = json!(acceptance);
}

pub fn show(engine: &Engine, run_or_request: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let mut out = json!({ "run_id": run.id });
    decorate(engine, &run, &mut out);
    out["result"] = match engine.latest_run_result(&run.id)? {
        Some(row) => json!({
            "digest": row.digest,
            "schema": row.schema,
            "bee_claim": row.bee_claim,
            "received_at": row.received_at,
            "late": row.late,
            "raw": serde_json::from_str::<Value>(&row.raw).unwrap_or(Value::Null),
        }),
        None => Value::Null,
    };
    Ok(out)
}

pub fn accept(engine: &Engine, corr: &str, override_unverified: bool) -> Result<Option<Value>> {
    let Some(newest) = engine.runs_for_corr(corr)?.into_iter().next() else {
        return Ok(None);
    };
    let run = newest.run;
    let facts = facts(engine, &run.id)?;
    let mut note = None;
    if facts.verification != "verified" {
        if !override_unverified {
            return Err(anyhow!(
                "run {} is {} ({}); accepting it needs --override-unverified",
                run.id,
                facts.verification,
                facts.reasons
            ));
        }
        note = Some(format!(
            "override-unverified: verification was {}",
            facts.verification
        ));
    }
    engine.set_run_acceptance(&RunAcceptance {
        run_id: run.id.clone(),
        state: "accepted".into(),
        actor: HUMAN.into(),
        at: now_rfc3339(),
        note: note.clone(),
    })?;
    Ok(Some(json!({
        "run_id": run.id,
        "acceptance": "accepted",
        "verification": facts.verification,
        "override": note.is_some(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::{Project, RunExpectation};
    use waggledance_core::SqliteStore;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn fixture(name: &str) -> String {
        let path = format!(
            "{}/../waggledance-core/tests/fixtures/bee-result-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn engine_with_run(status: &str) -> Engine {
        let engine = Engine::new(
            SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        engine
            .store
            .upsert_project(&Project {
                id: "waggledance".into(),
                name: "waggledance".into(),
                root_path: "/proj".into(),
                created_at: "2026-12-18T00:00:00Z".into(),
                last_seen_at: "2026-12-18T00:00:00Z".into(),
                orchestration_enabled: false,
            })
            .unwrap();
        let run = Run {
            id: "run-1".into(),
            project_id: "waggledance".into(),
            pane_id: "paseo:a".into(),
            preset_label: None,
            task: "t".into(),
            baseline: String::new(),
            marker: "m".into(),
            status: "working".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated_at: "2026-12-18T00:00:00Z".into(),
        };
        engine
            .insert_run_with_request(&run, None, Some("req-1"), None)
            .unwrap();
        engine
            .set_run_expectation(
                "run-1",
                &RunExpectation {
                    expected_revision: Some(SHA_A.into()),
                    criteria: Some(vec!["C1".into(), "C2".into()]),
                },
            )
            .unwrap();
        if status != "working" {
            engine
                .update_run_status(
                    "run-1",
                    status,
                    "2026-12-18T01:00:00Z",
                    None,
                    None,
                    "test",
                    None,
                )
                .unwrap();
        }
        engine
    }

    fn count_rows(engine: &Engine) -> i64 {
        engine.store.count_run_results("run-1").unwrap()
    }

    #[test]
    fn ingest_f01_stores_a_verified_result_and_the_run_reads_verified() {
        let engine = engine_with_run("working");
        let out = ingest(&engine, "run-1", &fixture("F01-code-pass")).unwrap();
        assert_eq!(out["verification"], "verified");
        assert_eq!(out["duplicate"], false);
        assert_eq!(out["late"], false);
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.verification, "verified");
        assert_eq!(facts.acceptance, "pending");
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "working");
    }

    #[test]
    fn ingest_resolves_the_run_by_request_id() {
        let engine = engine_with_run("working");
        let out = ingest(&engine, "req-1", &fixture("F01-code-pass")).unwrap();
        assert_eq!(out["run_id"], "run-1");
    }

    #[test]
    fn re_ingesting_the_same_result_adds_no_row() {
        let engine = engine_with_run("working");
        let raw = fixture("F01-code-pass");
        assert_eq!(ingest(&engine, "run-1", &raw).unwrap()["duplicate"], false);
        let again = ingest(&engine, "run-1", &raw).unwrap();
        assert_eq!(again["duplicate"], true);
        assert_eq!(count_rows(&engine), 1);
    }

    #[test]
    fn a_late_result_on_a_lost_run_is_stored_and_the_run_stays_lost() {
        let engine = engine_with_run("lost");
        let out = ingest(&engine, "run-1", &fixture("F09-late-result")).unwrap();
        assert_eq!(out["late"], true);
        assert_eq!(count_rows(&engine), 1);
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "lost");
        assert_eq!(show(&engine, "run-1").unwrap()["result"]["late"], true);
    }

    #[test]
    fn a_run_with_no_result_reads_unverified_with_the_legacy_reason() {
        let engine = engine_with_run("done");
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.verification, "unverified");
        assert_eq!(facts.reasons, json!([LEGACY_REASON]));
        assert_eq!(facts.acceptance, "pending");
        let mut row = json!({});
        decorate(
            &engine,
            &engine.get_run("run-1").unwrap().unwrap(),
            &mut row,
        );
        assert_eq!(row["run_state"], "done");
        assert_eq!(row["verification"], "unverified");
    }

    #[test]
    fn accept_is_refused_on_unverified_and_writes_nothing() {
        let engine = engine_with_run("done");
        let err = accept(&engine, "req-1", false).unwrap_err().to_string();
        assert!(err.contains("--override-unverified"), "{err}");
        assert!(engine.run_acceptance("run-1").unwrap().is_none());
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    #[test]
    fn accept_with_override_records_a_human_row_and_the_override_note() {
        let engine = engine_with_run("done");
        accept(&engine, "req-1", true).unwrap().unwrap();
        let row = engine.run_acceptance("run-1").unwrap().unwrap();
        assert_eq!(row.actor, "human");
        assert_eq!(row.state, "accepted");
        assert!(row.note.unwrap().contains("override-unverified"));
    }

    #[test]
    fn accept_on_a_verified_run_needs_no_override() {
        let engine = engine_with_run("done");
        ingest(&engine, "run-1", &fixture("F01-code-pass")).unwrap();
        let out = accept(&engine, "req-1", false).unwrap().unwrap();
        assert_eq!(out["override"], false);
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "accepted");
    }

    #[test]
    fn the_acceptance_table_refuses_any_actor_but_human() {
        let engine = engine_with_run("done");
        let err = engine.set_run_acceptance(&RunAcceptance {
            run_id: "run-1".into(),
            state: "accepted".into(),
            actor: "auto".into(),
            at: "2026-12-18T00:00:00Z".into(),
            note: None,
        });
        assert!(err.is_err());
        assert!(engine.run_acceptance("run-1").unwrap().is_none());
    }

    #[test]
    fn request_ids_outside_the_allowed_alphabet_are_refused_before_any_spawn() {
        for bad in ["", "a b", "a;b", "$(x)", "a/b", &"x".repeat(129)] {
            assert!(!valid_request_id(bad), "{bad}");
            assert!(fetch_from_bee(Path::new("/nonexistent"), bad).is_err());
        }
        assert!(valid_request_id("improve-261218-waggledance-v1:2"));
    }

    #[test]
    fn fetch_runs_the_fixed_argv_in_the_project_root() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("wd-fetch-{}", std::process::id()));
        let bin = dir.join(".bee/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = bin.join("bee");
        std::fs::write(&script, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = fetch_from_bee(&dir, "req-1").unwrap();
        assert_eq!(out, "result|show|--request-id|req-1|--json|");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

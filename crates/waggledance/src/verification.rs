use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use waggledance_core::bee_result::{content_digest, evaluate_raw, Expectation, Verdict};
use waggledance_core::bee_verdict::{
    acceptance_state, is_verdict_schema, parse_verdict, rederive, rederive_without_request,
    unknown_schema_derived, AcceptanceState, CiCheck, EvidenceResolver, NoTrustedSource,
    ProjectResolver, RefuseAll, Request, RequestCi, RequestCriterion, VerdictError, REQUEST_SCHEMA,
};
use waggledance_core::domain::{Run, RunAcceptance, RunExpectation, RunResultRow};
use waggledance_core::engine::now_rfc3339;
use waggledance_core::process::run_with_deadline;
use waggledance_core::repository::VerdictStored;
use waggledance_core::Engine;

pub const VERDICT_SHOW_ARGV: [&str; 2] = ["verdict", "show"];
pub const VERDICT_CHECK_ARGV: [&str; 2] = ["verdict", "check"];
pub const BEE_BIN_ENV: &str = "WAGGLEDANCE_BEE_BIN";
pub const NO_VERDICT: &str = "no-verdict";
pub const NO_VERDICT_REASON: &str = "no bee verdict is stored for this run";
pub const NO_VERDICT_COMMAND_REASON: &str =
    "this project's bee has no `verdict` command; nothing was ingested and none is needed";
pub const LEGACY_V1_REASON: &str = "legacy: bee.result/v1 is superseded by bee-verdict/1";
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

fn run_request_id(engine: &Engine, run: &Run) -> Result<String> {
    Ok(engine
        .run_request_id(&run.id)?
        .unwrap_or_else(|| run.id.clone()))
}

fn legacy_expectation(engine: &Engine, run: &Run, raw: &Value) -> Result<Expectation> {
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
        request_id: run_request_id(engine, run)?,
        expected_revision: stored.expected_revision,
        required_criteria,
    })
}

pub fn stored_request(engine: &Engine, run: &Run) -> Result<Option<Request>> {
    engine
        .run_request_body(&run.id)?
        .map(|body| Request::from_json(&body).map_err(|e| anyhow!("{e}")))
        .transpose()
}

pub struct RequestSpec {
    pub goal_id: String,
    pub task_id: String,
    pub event_id: String,
    pub profile: String,
    pub criteria: Vec<String>,
    pub expected_revision: Option<String>,
    pub ci_required: bool,
    pub ci_checks: Vec<String>,
    pub depends_on: Vec<String>,
}

fn checked_field(name: &str, value: &str) -> Result<()> {
    if valid_request_id(value) {
        return Ok(());
    }
    Err(anyhow!("{name} {value:?} is not [A-Za-z0-9._:-]{{1,128}}"))
}

fn build_request(request_id: String, project: String, spec: RequestSpec) -> Result<Request> {
    checked_field("request id", &request_id)?;
    checked_field("goal", &spec.goal_id)?;
    checked_field("task", &spec.task_id)?;
    checked_field("event", &spec.event_id)?;
    checked_field("profile", &spec.profile)?;
    if spec.criteria.is_empty() {
        return Err(anyhow!("a request needs at least one --criterion"));
    }
    for (name, values) in [
        ("criterion", &spec.criteria),
        ("ci check", &spec.ci_checks),
        ("depends-on", &spec.depends_on),
    ] {
        for value in values {
            checked_field(name, value)?;
        }
    }
    if let Some(revision) = &spec.expected_revision {
        checked_field("expected revision", revision)?;
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(dup) = spec.criteria.iter().find(|id| !seen.insert(id.as_str())) {
        return Err(anyhow!("criterion {dup:?} is listed twice"));
    }
    let ci = if spec.ci_required && !spec.ci_checks.is_empty() {
        RequestCi {
            required: true,
            checks: spec.ci_checks,
        }
    } else {
        RequestCi {
            required: spec.ci_required,
            ..RequestCi::default()
        }
    };
    Ok(Request {
        schema: REQUEST_SCHEMA.to_string(),
        request_id,
        event_id: spec.event_id,
        project,
        goal_id: spec.goal_id,
        task_id: spec.task_id,
        profile: spec.profile,
        expected_revision: spec.expected_revision,
        criteria: spec
            .criteria
            .into_iter()
            .map(|criterion_id| RequestCriterion {
                criterion_id,
                text: String::new(),
                required: true,
                scope: Vec::new(),
                evidence_kind: String::new(),
            })
            .collect(),
        ci,
        budget: json!({}),
        depends_on: spec.depends_on,
        issued_at: now_rfc3339(),
    })
}

pub fn author_request(engine: &Engine, run_or_request: &str, spec: RequestSpec) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let mut request = build_request(run_request_id(engine, &run)?, run.project_id.clone(), spec)?;
    if let Some(stored) = stored_request(engine, &run)? {
        request.issued_at = stored.issued_at.clone();
        let body = serde_json::to_string(&request)?;
        if engine.run_request_body(&run.id)?.as_deref() != Some(body.as_str()) {
            return Err(anyhow!(
                "run {} already has a stored request that differs; a stored request is never replaced",
                run.id
            ));
        }
        return Ok(serde_json::to_value(&request)?);
    }
    engine.set_run_request_body(&run.id, &serde_json::to_string(&request)?)?;
    engine.set_run_expectation(
        &run.id,
        &RunExpectation {
            expected_revision: request.expected_revision.clone(),
            criteria: Some(
                request
                    .criteria
                    .iter()
                    .map(|c| c.criterion_id.clone())
                    .collect(),
            ),
        },
    )?;
    Ok(serde_json::to_value(&request)?)
}

fn result_row(
    run: &Run,
    request_id: String,
    schema: Option<String>,
    raw_json: &str,
    verification: &str,
    reasons: &Value,
    bee_claim: Option<String>,
) -> RunResultRow {
    RunResultRow {
        run_id: Some(run.id.clone()),
        request_id: Some(request_id),
        project_id: run.project_id.clone(),
        schema,
        digest: content_digest(raw_json),
        raw: raw_json.to_string(),
        verification: verification.to_string(),
        reasons: reasons.to_string(),
        bee_claim,
        received_at: now_rfc3339(),
        late: TERMINAL.contains(&run.status.as_str()),
    }
}

pub fn ingest(engine: &Engine, run_or_request: &str, raw_json: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let parsed: Value =
        serde_json::from_str(raw_json).map_err(|e| anyhow!("bee result is not valid JSON: {e}"))?;
    let schema = parsed.get("schema").and_then(Value::as_str);
    if schema.is_some_and(is_verdict_schema) {
        ingest_verdict(engine, &run, raw_json)
    } else {
        ingest_legacy(engine, &run, raw_json, &parsed)
    }
}

fn ingest_legacy(engine: &Engine, run: &Run, raw_json: &str, parsed: &Value) -> Result<Value> {
    let exp = legacy_expectation(engine, run, parsed)?;
    let verdict = evaluate_raw(raw_json, &exp).map_err(|e| anyhow!("{e}"))?;
    let mut reasons = vec![json!(LEGACY_V1_REASON)];
    reasons.extend(
        serde_json::to_value(verdict.reasons())?
            .as_array()
            .cloned()
            .unwrap_or_default(),
    );
    let reasons = Value::Array(reasons);
    let bee_claim = parsed
        .get("verification")
        .and_then(Value::as_str)
        .map(str::to_string);
    let late = TERMINAL.contains(&run.status.as_str());
    let row = result_row(
        run,
        exp.request_id.clone(),
        parsed
            .get("schema")
            .and_then(Value::as_str)
            .map(str::to_string),
        raw_json,
        "unverified",
        &reasons,
        bee_claim.clone(),
    );
    let stored = engine.store.insert_legacy_result(&row)?;
    Ok(json!({
        "run_id": run.id,
        "run_state": run.status,
        "verification": "unverified",
        "legacy": true,
        "legacy_verdict": verdict_name(&verdict),
        "reasons": reasons,
        "bee_claim": bee_claim,
        "duplicate": stored == VerdictStored::Duplicate,
        "stale": stored == VerdictStored::Stale,
        "late": late,
    }))
}

fn ci_run_accepted(stdout: &[u8], run_id: &str, sha: &str, check: &str) -> Result<(), String> {
    let run: Value =
        serde_json::from_slice(stdout).map_err(|e| format!("gh run view output: {e}"))?;
    let named = run["workflowName"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(check))
        || run["jobs"].as_array().is_some_and(|jobs| {
            jobs.iter().any(|job| {
                job["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(check))
                    && job["conclusion"].as_str() == Some("success")
            })
        });
    let accepted = run["headSha"].as_str() == Some(sha)
        && run["status"].as_str() == Some("completed")
        && run["conclusion"].as_str() == Some("success")
        && named;
    if accepted {
        Ok(())
    } else {
        Err(format!(
            "ci run {run_id} is not a completed success of check {check} at {sha}"
        ))
    }
}

fn gh_run_check(root: PathBuf) -> CiCheck {
    Box::new(move |run_id, sha, check| {
        let mut cmd = std::process::Command::new("gh");
        cmd.args([
            "run",
            "view",
            run_id,
            "--json",
            "headSha,status,conclusion,workflowName,jobs",
        ])
        .current_dir(&root);
        let out = run_with_deadline(&mut cmd, None, FETCH_TIMEOUT, FETCH_CAP)
            .map_err(|e| format!("gh run view failed: {e:?}"))?;
        if out.truncated || out.code != Some(0) {
            return Err(format!("gh run view exited {:?}", out.code));
        }
        ci_run_accepted(&out.stdout, run_id, sha, check)
    })
}

fn resolver_for(engine: &Engine, run: &Run) -> Box<dyn EvidenceResolver> {
    match project_root_of(engine, run) {
        Ok(root) => Box::new(ProjectResolver::new(root.clone(), gh_run_check(root))),
        Err(_) => Box::new(RefuseAll),
    }
}

fn ingest_verdict(engine: &Engine, run: &Run, raw_json: &str) -> Result<Value> {
    let late = TERMINAL.contains(&run.status.as_str());
    let request_id = run_request_id(engine, run)?;
    let verdict = match parse_verdict(raw_json) {
        Ok(verdict) => verdict,
        Err(VerdictError::Malformed(message)) => return Err(anyhow!("{message}")),
        Err(VerdictError::UnknownSchema(schema)) => {
            let derived = unknown_schema_derived();
            let reasons = serde_json::to_value(&derived.reasons)?;
            let row = result_row(
                run,
                request_id,
                Some(schema),
                raw_json,
                derived.verification.as_str(),
                &reasons,
                None,
            );
            let inserted = engine.insert_run_result(&row)?;
            return Ok(json!({
                "run_id": run.id,
                "run_state": run.status,
                "verification": "unverified",
                "reasons": reasons,
                "bee_claim": Value::Null,
                "acceptance": "pending",
                "duplicate": !inserted,
                "stale": false,
                "late": late,
            }));
        }
    };
    let request = stored_request(engine, run)?;
    let (derived, acceptance) = match &request {
        Some(request) => {
            let resolver = resolver_for(engine, run);
            (
                rederive(&verdict, request, resolver.as_ref()),
                acceptance_state(&verdict, request, resolver.as_ref(), &NoTrustedSource),
            )
        }
        None => (rederive_without_request(&verdict), AcceptanceState::Pending),
    };
    let reasons = serde_json::to_value(&derived.reasons)?;
    let bee_claim = verdict.verification.map(|v| v.as_str().to_string());
    let row = result_row(
        run,
        request_id,
        Some(verdict.schema.clone()),
        raw_json,
        derived.verification.as_str(),
        &reasons,
        bee_claim.clone(),
    );
    let stored = engine.insert_verdict_result(
        &row,
        &verdict.event_id,
        &verdict.generated_at,
        verdict.stale,
    )?;
    Ok(json!({
        "run_id": run.id,
        "run_state": run.status,
        "verification": row.verification,
        "reasons": reasons,
        "bee_claim": bee_claim,
        "acceptance": acceptance.as_str(),
        "duplicate": stored == VerdictStored::Duplicate,
        "stale": stored == VerdictStored::Stale,
        "late": late,
    }))
}

fn bee_binary_from(over: Option<std::ffi::OsString>, project_root: &Path) -> PathBuf {
    match over.filter(|v| !v.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => project_root.join(".bee").join("bin").join("bee"),
    }
}

pub fn bee_binary(project_root: &Path) -> PathBuf {
    bee_binary_from(std::env::var_os(BEE_BIN_ENV), project_root)
}

fn run_bee(
    bee: &Path,
    project_root: &Path,
    args: &[&str],
) -> Result<waggledance_core::process::RunOutput> {
    let mut cmd = std::process::Command::new(bee);
    cmd.args(args).current_dir(project_root);
    let out = run_with_deadline(&mut cmd, None, FETCH_TIMEOUT, FETCH_CAP)
        .map_err(|e| anyhow!("bee verdict command failed: {e:?}"))?;
    if out.truncated {
        return Err(anyhow!("bee verdict output exceeded {FETCH_CAP} bytes"));
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeeAnswer {
    Verdict(String),
    NoVerdict,
    NoCommand,
}

fn is_unknown_command(out: &waggledance_core::process::RunOutput) -> bool {
    out.code != Some(0)
        && serde_json::from_slice::<Value>(&out.stdout)
            .is_ok_and(|answer| answer["kind"] == "unknown_command")
}

fn utf8(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|_| anyhow!("bee verdict output is not UTF-8"))
}

fn checked_request_id(request_id: &str) -> Result<()> {
    if valid_request_id(request_id) {
        return Ok(());
    }
    Err(anyhow!(
        "request id {request_id:?} is not [A-Za-z0-9._:-]{{1,128}}; refusing to fetch"
    ))
}

fn fetch_show(bee: &Path, project_root: &Path, request_id: &str) -> Result<BeeAnswer> {
    checked_request_id(request_id)?;
    let mut args: Vec<&str> = VERDICT_SHOW_ARGV.to_vec();
    args.extend(["--request-id", request_id, "--json"]);
    let out = run_bee(bee, project_root, &args)?;
    if is_unknown_command(&out) {
        return Ok(BeeAnswer::NoCommand);
    }
    match out.code {
        Some(0) => utf8(out.stdout).map(BeeAnswer::Verdict),
        Some(1) => Ok(BeeAnswer::NoVerdict),
        code => Err(anyhow!(
            "bee verdict show exited {code:?}: {}",
            out.stderr.trim()
        )),
    }
}

pub fn fetch_verdict(project_root: &Path, request_id: &str) -> Result<BeeAnswer> {
    fetch_show(&bee_binary(project_root), project_root, request_id)
}

fn run_check(bee: &Path, project_root: &Path, request: &Request) -> Result<BeeAnswer> {
    checked_request_id(&request.request_id)?;
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "wd-verify-request-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("request.json");
    let outcome = (|| {
        std::fs::write(&file, serde_json::to_vec(request)?)?;
        let file_arg = file.display().to_string();
        let mut args: Vec<&str> = VERDICT_CHECK_ARGV.to_vec();
        args.extend(["--request", &file_arg, "--json"]);
        let out = run_bee(bee, project_root, &args)?;
        if is_unknown_command(&out) {
            return Ok(BeeAnswer::NoCommand);
        }
        match out.code {
            Some(0 | 2) => utf8(out.stdout).map(BeeAnswer::Verdict),
            code => Err(anyhow!(
                "bee verdict check exited {code:?}: {}",
                out.stderr.trim()
            )),
        }
    })();
    std::fs::remove_dir_all(&dir).ok();
    outcome
}

pub fn check_verdict(project_root: &Path, request: &Request) -> Result<BeeAnswer> {
    run_check(&bee_binary(project_root), project_root, request)
}

fn project_root_of(engine: &Engine, run: &Run) -> Result<PathBuf> {
    Ok(engine
        .get_project(&run.project_id)?
        .ok_or_else(|| anyhow!("project not found: {}", run.project_id))?
        .root_path)
}

fn ingest_answer(engine: &Engine, run: &Run, request_id: &str, answer: BeeAnswer) -> Result<Value> {
    match answer {
        BeeAnswer::Verdict(raw) => ingest(engine, &run.id, &raw),
        BeeAnswer::NoVerdict => Err(anyhow!("bee has no verdict for request {request_id}")),
        BeeAnswer::NoCommand => {
            let mut out = show(engine, &run.id)?;
            out["ingested"] = json!(false);
            out["ingest_reason"] = json!(NO_VERDICT_COMMAND_REASON);
            Ok(out)
        }
    }
}

pub fn ingest_fetched(engine: &Engine, run_or_request: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let request_id = engine
        .run_request_id(&run.id)?
        .ok_or_else(|| anyhow!("run {} has no request id to fetch a bee verdict by", run.id))?;
    let root = project_root_of(engine, &run)?;
    let answer = fetch_verdict(&root, &request_id)?;
    ingest_answer(engine, &run, &request_id, answer)
}

pub fn ingest_checked(engine: &Engine, run_or_request: &str) -> Result<Value> {
    let run = resolve_run(engine, run_or_request)?;
    let root = project_root_of(engine, &run)?;
    let request = stored_request(engine, &run)?.ok_or_else(|| {
        anyhow!(
            "run {} has no stored request; author one with `waggledance result request` first",
            run.id
        )
    })?;
    let answer = check_verdict(&root, &request)?;
    ingest_answer(engine, &run, &request.request_id, answer)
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

fn verdict_acceptance(engine: &Engine, run_id: &str, raw: &str) -> AcceptanceState {
    let Ok(verdict) = parse_verdict(raw) else {
        return AcceptanceState::Pending;
    };
    let Ok(Some(run)) = engine.get_run(run_id) else {
        return AcceptanceState::Pending;
    };
    match stored_request(engine, &run) {
        Ok(Some(request)) => acceptance_state(
            &verdict,
            &request,
            resolver_for(engine, &run).as_ref(),
            &NoTrustedSource,
        ),
        _ => AcceptanceState::Pending,
    }
}

pub fn facts(engine: &Engine, run_id: &str) -> Result<Facts> {
    let latest = engine.latest_run_result(run_id)?;
    let (verification, reasons) = match &latest {
        Some(row) => (
            row.verification.clone(),
            serde_json::from_str(&row.reasons).unwrap_or_else(|_| json!([])),
        ),
        None => (NO_VERDICT.to_string(), json!([NO_VERDICT_REASON])),
    };
    let acceptance = match engine.run_acceptance(run_id)? {
        Some(row) if row.actor == HUMAN => row.state,
        _ => match &latest {
            Some(row) => match verdict_acceptance(engine, run_id, &row.raw) {
                state @ (AcceptanceState::Accepted | AcceptanceState::Declined) => {
                    state.as_str().to_string()
                }
                _ => "pending".to_string(),
            },
            None => "pending".to_string(),
        },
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
    out["review"] = crate::review::for_run(engine, &run);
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
    let mut overridden = false;
    if facts.verification == NO_VERDICT {
        note = Some("accepted with no bee verdict stored".to_string());
    } else if facts.verification != "verified" {
        if !override_unverified {
            return Err(anyhow!(
                "run {} is {} ({}); accepting it needs --override-unverified",
                run.id,
                facts.verification,
                facts.reasons
            ));
        }
        overridden = true;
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
        note,
    })?;
    Ok(Some(json!({
        "run_id": run.id,
        "acceptance": "accepted",
        "verification": facts.verification,
        "override": overridden,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::{Project, RunExpectation};
    use waggledance_core::SqliteStore;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn confirmation_body() -> String {
        json!({"state": "accepted", "by": "human", "goal_id": "g-1", "task_id": "t-1", "revision": SHA_A})
            .to_string()
    }

    fn confirmation_digest() -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(confirmation_body().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn project_root() -> &'static Path {
        static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        ROOT.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join(".bee/tests")).unwrap();
            let record = json!({"head": SHA_A, "green": true, "commands": [{"exit": 0}]});
            std::fs::write(dir.path().join(".bee/tests/c1.json"), record.to_string()).unwrap();
            std::fs::write(dir.path().join(".bee/confirm.json"), confirmation_body()).unwrap();
            dir
        })
        .path()
    }

    fn confirmation_ref() -> String {
        format!("confirmation:.bee/confirm.json@{}", confirmation_digest())
    }

    fn legacy_fixture(name: &str) -> String {
        let path = format!(
            "{}/../waggledance-core/tests/fixtures/bee-result-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn request_json() -> Value {
        json!({
            "schema": "bee-verify-request/1",
            "request_id": "req-1",
            "event_id": "ev-1",
            "project": "waggledance",
            "goal_id": "g-1",
            "task_id": "t-1",
            "profile": "code",
            "expected_revision": SHA_A,
            "criteria": [
                {"criterion_id": "C1", "text": "unit", "required": true, "scope": [], "evidence_kind": "test"}
            ],
            "ci": {"required": false, "checks": ["CI", "Windows"]},
            "budget": {},
            "depends_on": [],
            "issued_at": "2026-12-18T00:00:00Z"
        })
    }

    fn verdict_json(event: &str, generated_at: &str) -> Value {
        json!({
            "schema": "bee-verdict/1",
            "request_id": "req-1",
            "event_id": event,
            "project": "waggledance",
            "goal_id": "g-1",
            "task_id": "t-1",
            "profile": "code",
            "expected_revision": SHA_A,
            "revision": {"kind": "git", "sha": SHA_A, "matches_expected": true},
            "run_state": "finished",
            "verification": "verified",
            "acceptance": {"state": "pending_human", "by": null, "at": null,
                "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
                "confirmation_ref": null},
            "criteria": [{
                "criterion_id": "C1", "required": true, "outcome": "pass",
                "evidence_ref": format!("bee-test-record:.bee/tests/c1.json#{SHA_A}"),
                "executor": "bee-test", "observed_at": "2026-12-18T00:00:01Z",
                "tests": {"ran": 2, "passed": 2, "failed": 0, "skipped": 0, "exit_code": 0},
                "reason": null
            }],
            "remaining": [],
            "reasons": [],
            "report": {"done": "d", "proof": "p", "left": "l", "where": "w"},
            "generated_at": generated_at,
            "bee_version": "2.9.0"
        })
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
                root_path: project_root().to_path_buf(),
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

    fn engine_with_request(status: &str) -> Engine {
        let engine = engine_with_run(status);
        engine
            .set_run_request_body("run-1", &request_json().to_string())
            .unwrap();
        engine
    }

    fn count_rows(engine: &Engine) -> i64 {
        engine.store.count_run_results("run-1").unwrap()
    }

    fn ingest_value(engine: &Engine, value: &Value) -> Value {
        ingest(engine, "run-1", &value.to_string()).unwrap()
    }

    fn reason_codes(out: &Value) -> Vec<String> {
        out["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["code"].as_str().map(str::to_string))
            .collect()
    }

    #[test]
    fn a_verdict_for_the_stored_request_is_verified_and_the_run_state_is_untouched() {
        let engine = engine_with_request("working");
        let out = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(out["verification"], "verified", "{out}");
        assert_eq!(out["duplicate"], false);
        assert_eq!(out["stale"], false);
        assert_eq!(out["late"], false);
        assert_eq!(out["acceptance"], "pending");
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.verification, "verified");
        assert_eq!(facts.acceptance, "pending");
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "working");
    }

    #[test]
    fn ingest_resolves_the_run_by_request_id() {
        let engine = engine_with_request("working");
        let raw = verdict_json("ev-1", "2026-12-18T00:00:02Z").to_string();
        assert_eq!(ingest(&engine, "req-1", &raw).unwrap()["run_id"], "run-1");
    }

    #[test]
    fn a_verdict_with_another_identity_is_unverified_with_identity_mismatch() {
        let engine = engine_with_request("working");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["goal_id"] = json!("g-other");
        let out = ingest_value(&engine, &verdict);
        assert_eq!(out["verification"], "unverified");
        assert!(reason_codes(&out).contains(&"identity_mismatch".to_string()));
        assert_eq!(out["bee_claim"], "verified");
        assert!(reason_codes(&out).contains(&"claim_mismatch".to_string()));
    }

    #[test]
    fn a_swapped_identity_field_is_unverified_identity_mismatch_against_the_stored_body() {
        for (field, value) in [
            ("task_id", "t-swapped"),
            ("goal_id", "g-swapped"),
            ("event_id", "ev-swapped"),
            ("profile", "audit"),
        ] {
            let engine = engine_with_request("working");
            let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
            verdict[field] = json!(value);
            let out = ingest_value(&engine, &verdict);
            assert_eq!(out["verification"], "unverified", "{field}");
            let reasons = out["reasons"].to_string();
            assert!(reasons.contains("identity_mismatch"), "{field}: {reasons}");
            assert!(reasons.contains(field), "{field}: {reasons}");
        }
    }

    #[test]
    fn no_stored_body_is_unverified_even_for_a_fully_passing_verdict() {
        let engine = engine_with_run("working");
        let out = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(out["verification"], "unverified");
        assert_eq!(out["acceptance"], "pending");
        assert!(reason_codes(&out).contains(&"identity_mismatch".to_string()));
        assert!(out["reasons"].to_string().contains("no stored request"));
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "unverified");
    }

    #[test]
    fn no_stored_body_never_accepts_a_verdict_acceptance() {
        let engine = engine_with_run("done");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["acceptance"] = json!({
            "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
            "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
            "confirmation_ref": confirmation_ref()
        });
        assert_eq!(ingest_value(&engine, &verdict)["acceptance"], "pending");
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    #[test]
    fn check_without_a_stored_body_refuses_naming_the_request_verb() {
        let engine = engine_with_run("working");
        let err = ingest_checked(&engine, "run-1").unwrap_err().to_string();
        assert!(err.contains("waggledance result request"), "{err}");
        assert_eq!(count_rows(&engine), 0);
    }

    fn spec() -> RequestSpec {
        RequestSpec {
            goal_id: "g-1".into(),
            task_id: "t-1".into(),
            event_id: "ev-1".into(),
            profile: "code".into(),
            criteria: vec!["C1".into()],
            expected_revision: Some(SHA_A.into()),
            ci_required: false,
            ci_checks: Vec::new(),
            depends_on: Vec::new(),
        }
    }

    #[test]
    fn an_authored_request_round_trips_and_makes_the_verdict_verifiable() {
        let engine = engine_with_run("working");
        let out = author_request(&engine, "run-1", spec()).unwrap();
        let request = Request::from_json(&out.to_string()).unwrap();
        assert_eq!(request.schema, REQUEST_SCHEMA);
        assert_eq!(request.request_id, "req-1");
        assert_eq!(request.project, "waggledance");
        assert_eq!(request.goal_id, "g-1");
        assert_eq!(request.task_id, "t-1");
        assert_eq!(request.event_id, "ev-1");
        assert_eq!(request.profile, "code");
        assert_eq!(request.expected_revision.as_deref(), Some(SHA_A));
        assert_eq!(request.ci.checks, vec!["CI", "Windows"]);
        assert!(!request.ci.required);
        assert!(!request.issued_at.is_empty());
        assert_eq!(
            stored_request(&engine, &engine.get_run("run-1").unwrap().unwrap()).unwrap(),
            Some(request)
        );
        let expectation = engine.run_expectation("run-1").unwrap();
        assert_eq!(expectation.criteria, Some(vec!["C1".to_string()]));
        assert_eq!(expectation.expected_revision.as_deref(), Some(SHA_A));
        let verdict = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(verdict["verification"], "verified", "{verdict}");
    }

    #[test]
    fn an_authored_request_carries_the_ci_flags() {
        let engine = engine_with_run("working");
        let mut with_ci = spec();
        with_ci.ci_required = true;
        with_ci.ci_checks = vec!["Lint".into()];
        with_ci.depends_on = vec!["req-0".into()];
        let request = Request::from_json(
            &author_request(&engine, "run-1", with_ci)
                .unwrap()
                .to_string(),
        )
        .unwrap();
        assert!(request.ci.required);
        assert_eq!(request.ci.checks, vec!["Lint"]);
        assert_eq!(request.depends_on, vec!["req-0"]);
    }

    #[test]
    fn authoring_the_same_request_again_is_a_no_op_and_a_different_one_refuses() {
        let engine = engine_with_run("working");
        let first = author_request(&engine, "run-1", spec()).unwrap();
        let body = engine.run_request_body("run-1").unwrap().unwrap();
        assert_eq!(author_request(&engine, "run-1", spec()).unwrap(), first);
        assert_eq!(engine.run_request_body("run-1").unwrap().unwrap(), body);

        let mut other = spec();
        other.task_id = "t-other".into();
        let err = author_request(&engine, "run-1", other)
            .unwrap_err()
            .to_string();
        assert!(err.contains("never replaced"), "{err}");
        assert_eq!(engine.run_request_body("run-1").unwrap().unwrap(), body);
    }

    #[test]
    fn authoring_refuses_bad_ids_and_an_empty_criteria_list_and_stores_nothing() {
        let engine = engine_with_run("working");
        let mut bad = spec();
        bad.task_id = "t 1; rm".into();
        assert!(author_request(&engine, "run-1", bad).is_err());
        let mut none = spec();
        none.criteria.clear();
        assert!(author_request(&engine, "run-1", none).is_err());
        let mut twice = spec();
        twice.criteria = vec!["C1".into(), "C1".into()];
        assert!(author_request(&engine, "run-1", twice).is_err());
        assert_eq!(engine.run_request_body("run-1").unwrap(), None);
    }

    #[test]
    fn a_verdict_never_upgrades_what_bee_reported() {
        let engine = engine_with_request("working");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["verification"] = json!("rejected");
        let out = ingest_value(&engine, &verdict);
        assert_eq!(out["verification"], "rejected");
        assert_eq!(
            engine
                .latest_run_result("run-1")
                .unwrap()
                .unwrap()
                .verification,
            "rejected"
        );
    }

    #[test]
    fn the_same_request_and_event_stores_nothing_new() {
        let engine = engine_with_request("working");
        assert_eq!(
            ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"))["duplicate"],
            false
        );
        let again = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:09Z"));
        assert_eq!(again["duplicate"], true);
        assert_eq!(count_rows(&engine), 1);
    }

    #[test]
    fn an_older_verdict_is_kept_stale_and_never_replaces_the_newest() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:09Z"));
        let mut older = verdict_json("ev-old", "2026-12-18T00:00:01Z");
        older["verification"] = json!("rejected");
        let out = ingest_value(&engine, &older);
        assert_eq!(out["stale"], true);
        assert_eq!(out["duplicate"], false);
        assert_eq!(count_rows(&engine), 2);
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert_eq!(latest.verification, "verified");
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "verified");
        let stale_rows: i64 = engine.store.count_stale_run_results("run-1").unwrap();
        assert_eq!(stale_rows, 1);
    }

    fn ci_verdict(event: &str, generated_at: &str, reference: Value) -> Value {
        let mut verdict = verdict_json(event, generated_at);
        verdict["criteria"].as_array_mut().unwrap().push(json!({
            "criterion_id": "CI", "required": true, "outcome": "pass",
            "evidence_ref": reference, "executor": "ci:github",
            "observed_at": "2026-12-18T00:00:01Z", "reason": null
        }));
        verdict
    }

    fn engine_with_required_ci() -> Engine {
        let engine = engine_with_run("working");
        let mut request = request_json();
        request["ci"]["required"] = json!(true);
        engine
            .set_run_request_body("run-1", &request.to_string())
            .unwrap();
        engine
    }

    #[test]
    fn fixture_ci_evidence_with_no_ref_never_reads_verified_or_accepted() {
        for reference in [json!(null), json!(""), json!("ci:")] {
            let engine = engine_with_required_ci();
            let mut verdict = ci_verdict("ev-1", "2026-12-18T00:00:02Z", reference.clone());
            verdict["evidence_mode"] = json!("fixture");
            verdict["reasons"] = json!([{"code": "fixture_evidence"}]);
            verdict["acceptance"] = json!({
                "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
                "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
                "confirmation_ref": confirmation_ref()
            });
            let out = ingest_value(&engine, &verdict);
            assert_eq!(out["verification"], "unverified", "{reference}: {out}");
            assert!(
                reason_codes(&out).contains(&"ci_missing".to_string()),
                "{reference}: {out}"
            );
            assert_eq!(out["acceptance"], "pending", "{reference}");
            let facts = facts(&engine, "run-1").unwrap();
            assert_eq!(facts.verification, "unverified", "{reference}");
            assert_eq!(facts.acceptance, "pending", "{reference}");
        }
    }

    fn gh_run(workflow: &str, jobs: &[&str]) -> Vec<u8> {
        json!({
            "headSha": SHA_A, "status": "completed", "conclusion": "success",
            "workflowName": workflow,
            "jobs": jobs.iter().map(|n| json!({"name": n, "conclusion": "success"})).collect::<Vec<_>>()
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn a_completed_success_of_another_workflow_does_not_pass_the_ci_check() {
        let other = gh_run("release", &["build", "package"]);
        assert!(ci_run_accepted(&other, "9", SHA_A, "CI").is_err());
        assert!(ci_run_accepted(&gh_run("ci", &["test"]), "9", SHA_A, "CI").is_ok());
        assert!(
            ci_run_accepted(&gh_run("release", &["Windows", "x"]), "9", SHA_A, "windows").is_ok()
        );
        assert!(ci_run_accepted(&gh_run("CI", &[]), "9", SHA_A, "ci").is_ok());
        assert!(ci_run_accepted(&gh_run("ci-extra", &["tests"]), "9", SHA_A, "CI").is_err());
        let no_name = json!({"headSha": SHA_A, "status": "completed", "conclusion": "success"})
            .to_string()
            .into_bytes();
        assert!(ci_run_accepted(&no_name, "9", SHA_A, "CI").is_err());
        let failed = json!({"headSha": SHA_A, "status": "completed", "conclusion": "failure",
            "workflowName": "CI", "jobs": []})
        .to_string()
        .into_bytes();
        assert!(ci_run_accepted(&failed, "9", SHA_A, "CI").is_err());
        let moved =
            json!({"headSha": "b".repeat(40), "status": "completed", "conclusion": "success",
            "workflowName": "CI", "jobs": []})
            .to_string()
            .into_bytes();
        assert!(ci_run_accepted(&moved, "9", SHA_A, "CI").is_err());
    }

    #[test]
    fn a_replayed_older_event_carrying_accepted_leaves_the_latest_and_acceptance() {
        let engine = engine_with_request("done");
        ingest_value(&engine, &verdict_json("ev-new", "2026-12-18T00:00:09Z"));
        let mut replay = verdict_json("ev-old", "2026-12-18T00:00:01Z");
        replay["acceptance"] = json!({
            "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
            "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
            "confirmation_ref": confirmation_ref()
        });
        for _ in 0..2 {
            ingest_value(&engine, &replay);
        }
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert!(latest.raw.contains("ev-new"));
        assert!(!latest.raw.contains("accepted"));
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
        assert_eq!(count_rows(&engine), 2);
    }

    #[test]
    fn a_far_future_generated_at_is_stale_and_a_later_honest_verdict_is_latest() {
        let engine = engine_with_request("working");
        let out = ingest_value(&engine, &verdict_json("ev-future", "2999-01-01T00:00:00Z"));
        assert_eq!(out["stale"], true, "{out}");
        assert!(engine.latest_run_result("run-1").unwrap().is_none());
        let mut honest = verdict_json("ev-honest", "2026-12-18T00:00:09Z");
        honest["criteria"][0]["outcome"] = json!("missing");
        honest["verification"] = json!("unverified");
        let out = ingest_value(&engine, &honest);
        assert_eq!(out["stale"], false, "{out}");
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert!(latest.raw.contains("ev-honest"));
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "unverified");
    }

    #[test]
    fn a_legacy_result_after_a_verdict_never_becomes_latest() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        let legacy = legacy_fixture("F05-ci-failed");
        let out = ingest(&engine, "run-1", &legacy).unwrap();
        assert_eq!(out["duplicate"], false);
        assert_eq!(out["stale"], true, "{out}");
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert_eq!(latest.schema.as_deref(), Some("bee-verdict/1"));
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "verified");
        assert_eq!(count_rows(&engine), 2);
    }

    fn fixture_mode(mut verdict: Value) -> Value {
        verdict["evidence_mode"] = json!("fixture");
        verdict["reasons"] = json!([{"code": "fixture_evidence"}]);
        verdict["acceptance"] = json!({
            "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
            "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
            "confirmation_ref": confirmation_ref()
        });
        verdict
    }

    fn latest_raw(engine: &Engine) -> String {
        engine.latest_run_result("run-1").unwrap().unwrap().raw
    }

    fn at_offset(seconds: i64) -> String {
        use time::format_description::well_known::Rfc3339;
        (time::OffsetDateTime::now_utc() + time::Duration::seconds(seconds))
            .format(&Rfc3339)
            .unwrap()
    }

    #[test]
    fn wg47t_fixture_ci_with_no_resolvable_ref_never_reads_verified_through_ingest() {
        let refs = [
            json!(null),
            json!(""),
            json!("ci:"),
            json!(format!("ci:F01-fixture@{SHA_A}")),
            json!(format!("ci:@{SHA_A}")),
            json!("ci:101"),
            json!(format!("ci:101@{}", "b".repeat(40))),
        ];
        for reference in refs {
            let engine = engine_with_required_ci();
            let verdict = fixture_mode(ci_verdict(
                "ev-1",
                "2026-12-18T00:00:02Z",
                reference.clone(),
            ));
            let out = ingest_value(&engine, &verdict);
            assert_eq!(out["verification"], "unverified", "{reference}: {out}");
            assert_eq!(out["acceptance"], "pending", "{reference}: {out}");
            let codes = reason_codes(&out);
            assert!(
                codes
                    .iter()
                    .any(|c| c == "ci_missing" || c == "dangling_evidence"),
                "{reference}: {out}"
            );
            let facts = facts(&engine, "run-1").unwrap();
            assert_eq!(facts.verification, "unverified", "{reference}");
            assert_eq!(facts.acceptance, "pending", "{reference}");
            assert_eq!(
                engine
                    .latest_run_result("run-1")
                    .unwrap()
                    .unwrap()
                    .verification,
                "unverified",
                "{reference}"
            );
        }
    }

    #[test]
    fn wg47t_fixture_payload_fields_alone_neither_verify_nor_block_a_run_without_required_ci() {
        let engine = engine_with_request("working");
        let out = ingest_value(
            &engine,
            &fixture_mode(verdict_json("ev-1", "2026-12-18T00:00:02Z")),
        );
        assert_eq!(out["verification"], "verified", "{out}");
        assert_eq!(out["acceptance"], "pending", "{out}");
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    fn gh_json(sha: &str, status: &str, conclusion: &str, workflow: Value, jobs: Value) -> Vec<u8> {
        json!({"headSha": sha, "status": status, "conclusion": conclusion,
            "workflowName": workflow, "jobs": jobs})
        .to_string()
        .into_bytes()
    }

    #[test]
    fn wg47t_only_a_completed_success_of_the_named_check_at_the_sha_passes() {
        let other_sha = "b".repeat(40);
        let jobs = |names: &[&str]| {
            json!(names
                .iter()
                .map(|n| json!({"name": n, "conclusion": "success"}))
                .collect::<Vec<_>>())
        };
        let cases: Vec<(&str, Vec<u8>, &str, bool)> = vec![
            (
                "other workflow, no job",
                gh_json(
                    SHA_A,
                    "completed",
                    "success",
                    json!("release"),
                    jobs(&["build", "package"]),
                ),
                "CI",
                false,
            ),
            (
                "matching workflow",
                gh_json(SHA_A, "completed", "success", json!("CI"), jobs(&[])),
                "CI",
                true,
            ),
            (
                "matching job only",
                gh_json(
                    SHA_A,
                    "completed",
                    "success",
                    json!("release"),
                    jobs(&["build", "CI"]),
                ),
                "CI",
                true,
            ),
            (
                "case-differing workflow",
                gh_json(SHA_A, "completed", "success", json!("ci"), jobs(&[])),
                "CI",
                true,
            ),
            (
                "case-differing job",
                gh_json(
                    SHA_A,
                    "completed",
                    "success",
                    json!("x"),
                    jobs(&["WINDOWS"]),
                ),
                "Windows",
                true,
            ),
            (
                "wrong headSha",
                gh_json(
                    &other_sha,
                    "completed",
                    "success",
                    json!("CI"),
                    jobs(&["CI"]),
                ),
                "CI",
                false,
            ),
            (
                "in progress",
                gh_json(SHA_A, "in_progress", "", json!("CI"), jobs(&["CI"])),
                "CI",
                false,
            ),
            (
                "conclusion failure",
                gh_json(SHA_A, "completed", "failure", json!("CI"), jobs(&["CI"])),
                "CI",
                false,
            ),
            (
                "conclusion cancelled",
                gh_json(SHA_A, "completed", "cancelled", json!("CI"), jobs(&["CI"])),
                "CI",
                false,
            ),
            (
                "prefix workflow",
                gh_json(
                    SHA_A,
                    "completed",
                    "success",
                    json!("CI-nightly"),
                    jobs(&["CI lint"]),
                ),
                "CI",
                false,
            ),
            (
                "padded name",
                gh_json(SHA_A, "completed", "success", json!(" CI"), jobs(&["CI "])),
                "CI",
                false,
            ),
            (
                "null workflow and jobs",
                gh_json(SHA_A, "completed", "success", json!(null), json!(null)),
                "CI",
                false,
            ),
        ];
        for (label, stdout, check, expect) in cases {
            assert_eq!(
                ci_run_accepted(&stdout, "7", SHA_A, check).is_ok(),
                expect,
                "{label}"
            );
        }
        assert!(ci_run_accepted(b"not json", "7", SHA_A, "CI").is_err());
    }

    #[test]
    fn wg47t_a_duplicate_event_carrying_accepted_after_a_newer_verdict_changes_nothing() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        let mut newer = verdict_json("ev-2", "2026-12-18T00:00:09Z");
        newer["criteria"][0]["outcome"] = json!("missing");
        ingest_value(&engine, &newer);
        let replay = fixture_mode(verdict_json("ev-1", "2026-12-18T00:00:30Z"));
        let out = ingest_value(&engine, &replay);
        assert_eq!(out["duplicate"], true, "{out}");
        assert!(latest_raw(&engine).contains("ev-2"));
        assert!(!latest_raw(&engine).contains("accepted"));
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.acceptance, "pending");
        assert_eq!(facts.verification, "unverified");
        assert_eq!(count_rows(&engine), 2);
    }

    #[test]
    fn wg47t_an_older_generated_at_is_stale_even_after_a_stale_row() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-5", "2026-12-18T00:00:05Z"));
        let out = ingest_value(&engine, &verdict_json("ev-3", "2026-12-18T00:00:03Z"));
        assert_eq!(out["stale"], true, "{out}");
        let out = ingest_value(&engine, &verdict_json("ev-4", "2026-12-18T00:00:04Z"));
        assert_eq!(out["stale"], true, "{out}");
        assert!(latest_raw(&engine).contains("ev-5"));
        let out = ingest_value(&engine, &verdict_json("ev-6", "2026-12-18T00:00:06Z"));
        assert_eq!(out["stale"], false, "{out}");
        assert!(latest_raw(&engine).contains("ev-6"));
    }

    #[test]
    fn wg47t_the_future_skew_boundary_is_three_hundred_seconds_after_receipt() {
        let engine = engine_with_request("working");
        let run = engine.get_run("run-1").unwrap().unwrap();
        let row = |raw: &str| {
            let mut row = result_row(
                &run,
                "req-1".into(),
                Some("bee-verdict/1".into()),
                raw,
                "verified",
                &json!([]),
                None,
            );
            row.received_at = "2026-12-18T00:00:00Z".into();
            row
        };
        let store = &engine.store;
        let over = store
            .insert_verdict_result(&row("r301"), "e301", "2026-12-18T00:05:01Z", false)
            .unwrap();
        assert_eq!(over, VerdictStored::Stale);
        let under = store
            .insert_verdict_result(&row("r299"), "e299", "2026-12-18T00:04:59Z", false)
            .unwrap();
        assert_eq!(under, VerdictStored::New);
        assert_eq!(latest_raw(&engine), "r299");
    }

    #[test]
    fn wg47t_through_ingest_a_generated_at_just_inside_the_skew_is_latest_and_just_past_it_is_stale(
    ) {
        let engine = engine_with_request("working");
        let out = ingest_value(&engine, &verdict_json("ev-past", &at_offset(320)));
        assert_eq!(out["stale"], true, "{out}");
        assert!(engine.latest_run_result("run-1").unwrap().is_none());
        let out = ingest_value(&engine, &verdict_json("ev-near", &at_offset(290)));
        assert_eq!(out["stale"], false, "{out}");
        assert!(latest_raw(&engine).contains("ev-near"));
    }

    #[test]
    fn wg47t_after_a_far_future_verdict_each_newer_honest_verdict_becomes_latest() {
        let engine = engine_with_request("working");
        let out = ingest_value(
            &engine,
            &fixture_mode(verdict_json("ev-future", "9999-12-31T23:59:59Z")),
        );
        assert_eq!(out["stale"], true, "{out}");
        for (event, at) in [
            ("ev-a", "2026-12-18T00:00:02Z"),
            ("ev-b", "2026-12-18T00:00:09Z"),
        ] {
            let out = ingest_value(&engine, &verdict_json(event, at));
            assert_eq!(out["stale"], false, "{event}: {out}");
            assert!(latest_raw(&engine).contains(event), "{event}");
        }
        let out = ingest_value(&engine, &verdict_json("ev-old", "2026-12-18T00:00:05Z"));
        assert_eq!(out["stale"], true, "{out}");
        assert!(latest_raw(&engine).contains("ev-b"));
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    #[test]
    fn wg47t_an_empty_generated_at_never_hides_a_later_honest_verdict() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-empty", ""));
        let out = ingest_value(&engine, &verdict_json("ev-honest", "2026-12-18T00:00:09Z"));
        assert_eq!(out["stale"], false, "{out}");
        assert!(latest_raw(&engine).contains("ev-honest"));
        let out = ingest_value(&engine, &verdict_json("ev-empty-2", ""));
        assert_eq!(out["stale"], true, "{out}");
        assert!(latest_raw(&engine).contains("ev-honest"));
    }

    #[test]
    fn a_generated_at_that_is_not_rfc3339_never_hides_a_later_honest_verdict() {
        for junk in ["zzzz", "9999-12-31", "9999-12-31T00:00:00"] {
            let engine = engine_with_request("working");
            let out = ingest_value(&engine, &verdict_json("ev-junk", junk));
            assert_eq!(out["stale"], true, "{junk}: {out}");
            let out = ingest_value(&engine, &verdict_json("ev-honest", "2026-12-18T00:00:09Z"));
            assert_eq!(out["stale"], false, "{junk}: {out}");
            assert!(latest_raw(&engine).contains("ev-honest"), "{junk}");
        }
    }

    #[test]
    fn a_required_ci_is_met_only_by_a_ci_run_ref() {
        for executor in ["ci:github", "bee-test"] {
            let engine = engine_with_required_ci();
            let mut verdict = ci_verdict(
                "ev-1",
                "2026-12-18T00:00:02Z",
                json!(format!("bee-test-record:.bee/tests/c1.json#{SHA_A}")),
            );
            verdict["evidence_mode"] = json!("fixture");
            verdict["reasons"] = json!([{"code": "fixture_evidence"}]);
            verdict["criteria"][1]["executor"] = json!(executor);
            let out = ingest_value(&engine, &verdict);
            assert_eq!(out["verification"], "unverified", "{executor}: {out}");
            assert!(
                reason_codes(&out).contains(&"ci_missing".to_string()),
                "{executor}: {out}"
            );
            assert_eq!(
                facts(&engine, "run-1").unwrap().verification,
                "unverified",
                "{executor}"
            );
        }
    }

    #[test]
    fn a_skipped_cancelled_or_failed_job_of_the_check_name_does_not_pass() {
        for conclusion in ["skipped", "cancelled", "failure"] {
            let run = json!({"headSha": SHA_A, "status": "completed", "conclusion": "success",
                "workflowName": "release",
                "jobs": [{"name": "CI", "conclusion": conclusion}]})
            .to_string()
            .into_bytes();
            assert!(
                ci_run_accepted(&run, "9", SHA_A, "CI").is_err(),
                "{conclusion}"
            );
        }
        let passing = json!({"headSha": SHA_A, "status": "completed", "conclusion": "success",
            "workflowName": "release",
            "jobs": [{"name": "CI", "conclusion": "skipped"}, {"name": "ci", "conclusion": "success"}]})
        .to_string()
        .into_bytes();
        assert!(ci_run_accepted(&passing, "9", SHA_A, "CI").is_ok());
    }

    #[test]
    fn wg47t_a_legacy_result_before_a_verdict_is_not_stale_and_the_verdict_replaces_it() {
        let engine = engine_with_request("working");
        let legacy = legacy_fixture("F01-code-pass");
        let out = ingest(&engine, "run-1", &legacy).unwrap();
        assert_eq!(out["stale"], false, "{out}");
        assert_eq!(out["duplicate"], false, "{out}");
        let again = ingest(&engine, "run-1", &legacy).unwrap();
        assert_eq!(again["duplicate"], true, "{again}");
        assert_eq!(again["stale"], false, "{again}");
        assert_eq!(count_rows(&engine), 1);
        let out = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(out["stale"], false, "{out}");
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert_eq!(latest.schema.as_deref(), Some("bee-verdict/1"));
        let after = ingest(&engine, "run-1", &legacy).unwrap();
        assert_eq!(after["duplicate"], true, "{after}");
        assert_eq!(count_rows(&engine), 2);
        let other = ingest(&engine, "run-1", &legacy_fixture("F06-missing-criterion")).unwrap();
        assert_eq!(other["stale"], true, "{other}");
        assert_eq!(other["duplicate"], false, "{other}");
        let latest = engine.latest_run_result("run-1").unwrap().unwrap();
        assert_eq!(latest.schema.as_deref(), Some("bee-verdict/1"));
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "verified");
        assert_eq!(count_rows(&engine), 3);
    }

    const WG48T_EXECUTORS: [&str; 7] = [
        "bee-test",
        "ci:github",
        "rerun:isolated-worktree",
        "reviewer",
        "self-reported",
        "human",
        "made-up",
    ];

    fn wg48t_non_ci_refs() -> Vec<String> {
        use sha2::{Digest, Sha256};
        let record = std::fs::read(project_root().join(".bee/tests/c1.json")).unwrap();
        let digest: String = Sha256::digest(&record)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        vec![
            format!("bee-test-record:.bee/tests/c1.json#{SHA_A}"),
            format!("artifact:.bee/tests/c1.json@{digest}"),
            confirmation_ref(),
            format!("CI:101@{SHA_A}"),
            format!(" ci:101@{SHA_A}"),
            "https://github.com/o/r/actions/runs/101".to_string(),
        ]
    }

    #[test]
    fn wg48t_through_ingest_required_ci_is_never_met_by_a_non_ci_ref_for_any_executor() {
        for reference in wg48t_non_ci_refs() {
            for executor in WG48T_EXECUTORS {
                let engine = engine_with_required_ci();
                let mut verdict =
                    fixture_mode(ci_verdict("ev-1", "2026-12-18T00:00:02Z", json!(reference)));
                verdict["criteria"][1]["executor"] = json!(executor);
                let out = ingest_value(&engine, &verdict);
                let case = format!("{executor} {reference}");
                assert_eq!(out["verification"], "unverified", "{case}: {out}");
                assert_eq!(out["acceptance"], "pending", "{case}: {out}");
                assert!(
                    reason_codes(&out).contains(&"ci_missing".to_string()),
                    "{case}: {out}"
                );
                let facts = facts(&engine, "run-1").unwrap();
                assert_eq!(facts.verification, "unverified", "{case}");
                assert_eq!(facts.acceptance, "pending", "{case}");
            }
        }
    }

    #[test]
    fn wg48t_no_generated_at_spelling_hides_a_later_honest_verdict() {
        for spelling in [
            "zzzz",
            "9999-12-31",
            "9999-12-31T23:59:59",
            "9999-12-31 23:59:59Z",
            "9999-12-31T23:59:59+07:00",
            "9999-12-31t23:59:59z",
            "9999-12-31T23:59:60Z",
            "9999-12-31T23:59:59.999999999Z",
            "",
            " ",
        ] {
            let engine = engine_with_request("working");
            let out = ingest_value(&engine, &verdict_json("ev-odd", spelling));
            assert_eq!(out["stale"], true, "{spelling:?}: {out}");
            let out = ingest_value(&engine, &verdict_json("ev-honest", "2026-12-18T00:00:09Z"));
            assert_eq!(out["stale"], false, "{spelling:?}: {out}");
            assert!(latest_raw(&engine).contains("ev-honest"), "{spelling:?}");
            let out = ingest_value(&engine, &verdict_json("ev-odd-2", spelling));
            assert_eq!(out["stale"], true, "{spelling:?}: {out}");
            let out = ingest_value(&engine, &verdict_json("ev-later", "2026-12-18T00:00:10Z"));
            assert_eq!(out["stale"], false, "{spelling:?}: {out}");
            assert!(latest_raw(&engine).contains("ev-later"), "{spelling:?}");
        }
    }

    #[test]
    fn wg48t_a_valid_offset_spelling_inside_the_skew_is_not_stale_and_orders_by_instant() {
        use time::format_description::well_known::Rfc3339;
        for offset in [
            time::UtcOffset::from_hms(7, 0, 0).unwrap(),
            time::UtcOffset::from_hms(-5, 0, 0).unwrap(),
        ] {
            let engine = engine_with_request("working");
            let near = (time::OffsetDateTime::now_utc() + time::Duration::seconds(200))
                .to_offset(offset)
                .format(&Rfc3339)
                .unwrap();
            let out = ingest_value(&engine, &verdict_json("ev-near", &near));
            assert_eq!(out["stale"], false, "{near}: {out}");
            assert!(latest_raw(&engine).contains("ev-near"), "{near}");
            let lower = near.to_lowercase();
            let out = ingest_value(&engine, &verdict_json("ev-lower", &lower));
            assert_eq!(out["stale"], false, "{lower}: {out}");
            assert!(latest_raw(&engine).contains("ev-lower"), "{lower}");
            let far = (time::OffsetDateTime::now_utc() + time::Duration::seconds(400))
                .to_offset(offset)
                .format(&Rfc3339)
                .unwrap();
            let out = ingest_value(&engine, &verdict_json("ev-far", &far));
            assert_eq!(out["stale"], true, "{far}: {out}");
            assert!(latest_raw(&engine).contains("ev-lower"), "{far}");
        }
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-utc", "2026-12-18T00:00:09Z"));
        let out = ingest_value(
            &engine,
            &verdict_json("ev-earlier", "2026-12-18T06:59:59+07:00"),
        );
        assert_eq!(out["stale"], true, "{out}");
        let out = ingest_value(
            &engine,
            &verdict_json("ev-later", "2026-12-18T07:00:10+07:00"),
        );
        assert_eq!(out["stale"], false, "{out}");
        assert!(latest_raw(&engine).contains("ev-later"));
    }

    #[test]
    fn wg48t_the_skew_boundary_holds_below_a_second_and_across_offsets() {
        let cases = [
            (
                "2026-12-18T00:00:00.900Z",
                "2026-12-18T00:05:00.900Z",
                false,
            ),
            ("2026-12-18T00:00:00.900Z", "2026-12-18T00:05:00.901Z", true),
            (
                "2026-12-18T00:00:00.900Z",
                "2026-12-18T00:05:00.900000001Z",
                true,
            ),
            ("2026-12-18T00:00:00.900Z", "2026-12-18T00:05:01Z", true),
            (
                "2026-12-18T00:00:00.900Z",
                "2026-12-18T00:05:00.800Z",
                false,
            ),
            (
                "2026-12-18T07:00:00.900+07:00",
                "2026-12-18T00:05:01Z",
                true,
            ),
            (
                "2026-12-18T07:00:00.900+07:00",
                "2026-12-18T00:05:00.800Z",
                false,
            ),
            (
                "2026-12-18T00:00:00.900Z",
                "2026-12-18T07:05:01+07:00",
                true,
            ),
            (
                "2026-12-18T00:00:00.900Z",
                "2026-12-18T07:05:00.800+07:00",
                false,
            ),
            (
                "2026-12-17T19:00:00.900-05:00",
                "2026-12-18T00:05:00.901Z",
                true,
            ),
            (
                "2026-12-17T19:00:00.900-05:00",
                "2026-12-18T00:05:00.900Z",
                false,
            ),
            (
                "2026-12-18T00:00:00Z",
                "2026-12-18T00:05:00.000000001Z",
                true,
            ),
        ];
        for (received, generated, stale) in cases {
            let engine = engine_with_request("working");
            let run = engine.get_run("run-1").unwrap().unwrap();
            let mut row = result_row(
                &run,
                "req-1".into(),
                Some("bee-verdict/1".into()),
                "r",
                "verified",
                &json!([]),
                None,
            );
            row.received_at = received.into();
            let stored = engine
                .store
                .insert_verdict_result(&row, "e", generated, false)
                .unwrap();
            let expected = if stale {
                VerdictStored::Stale
            } else {
                VerdictStored::New
            };
            assert_eq!(stored, expected, "{received} -> {generated}");
        }
    }

    #[test]
    fn wg48t_a_job_match_passes_only_when_that_job_succeeded() {
        let job = |conclusion: Value| json!({"name": "CI", "conclusion": conclusion});
        let missing = json!({"name": "CI"});
        let jobs = [
            job(json!("skipped")),
            job(json!("cancelled")),
            job(json!("failure")),
            job(json!("neutral")),
            job(json!("timed_out")),
            job(json!("")),
            job(Value::Null),
            missing,
        ];
        for job in jobs {
            let run = gh_json(
                SHA_A,
                "completed",
                "success",
                json!("release"),
                json!([job]),
            );
            assert!(ci_run_accepted(&run, "9", SHA_A, "CI").is_err(), "{job}");
            let with_other = gh_json(
                SHA_A,
                "completed",
                "success",
                json!("release"),
                json!([job, {"name": "lint", "conclusion": "success"}]),
            );
            assert!(
                ci_run_accepted(&with_other, "9", SHA_A, "CI").is_err(),
                "{job}"
            );
        }
        let ok = gh_json(
            SHA_A,
            "completed",
            "success",
            json!("release"),
            json!([{"name": "CI", "conclusion": "success"}]),
        );
        assert!(ci_run_accepted(&ok, "9", SHA_A, "CI").is_ok());
        let failed_run = gh_json(
            SHA_A,
            "completed",
            "failure",
            json!("release"),
            json!([{"name": "CI", "conclusion": "success"}]),
        );
        assert!(ci_run_accepted(&failed_run, "9", SHA_A, "CI").is_err());
    }

    #[test]
    fn a_newer_verdict_replaces_the_latest() {
        let engine = engine_with_request("working");
        ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:01Z"));
        let mut newer = verdict_json("ev-2", "2026-12-18T00:00:09Z");
        newer["criteria"][0]["outcome"] = json!("missing");
        newer["verification"] = json!("unverified");
        let out = ingest_value(&engine, &newer);
        assert_eq!(out["stale"], false);
        assert_eq!(facts(&engine, "run-1").unwrap().verification, "unverified");
    }

    #[test]
    fn an_unknown_schema_major_is_stored_unverified_without_a_panic() {
        let engine = engine_with_request("working");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["schema"] = json!("bee-verdict/2");
        let out = ingest_value(&engine, &verdict);
        assert_eq!(out["verification"], "unverified");
        assert_eq!(reason_codes(&out), vec!["unknown_schema_version"]);
        assert_eq!(count_rows(&engine), 1);
    }

    #[test]
    fn a_malformed_verdict_is_an_error_and_stores_nothing() {
        let engine = engine_with_request("working");
        let err = ingest(
            &engine,
            "run-1",
            r#"{"schema":"bee-verdict/1","criteria":"nope"}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("expected"), "{err}");
        assert_eq!(count_rows(&engine), 0);
    }

    #[test]
    fn a_late_verdict_on_a_lost_run_is_stored_and_the_run_stays_lost() {
        let engine = engine_with_request("lost");
        let out = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(out["late"], true);
        assert_eq!(count_rows(&engine), 1);
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "lost");
        assert_eq!(show(&engine, "run-1").unwrap()["result"]["late"], true);
    }

    #[test]
    fn a_resolving_confirmation_in_the_verdict_stays_pending_without_a_trusted_source() {
        let engine = engine_with_request("done");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["acceptance"] = json!({
            "state": "accepted", "by": "human", "at": "2026-12-18T01:00:00Z",
            "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
            "confirmation_ref": confirmation_ref()
        });
        let out = ingest_value(&engine, &verdict);
        assert_eq!(out["acceptance"], "pending");
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");

        let engine = engine_with_request("done");
        verdict["acceptance"]["scope"]["task_id"] = json!("t-other");
        assert_eq!(ingest_value(&engine, &verdict)["acceptance"], "pending");
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    #[test]
    fn a_made_up_confirmation_or_an_agent_never_accepts_and_facts_agree() {
        for (by, reference) in [
            ("human", "made-up".to_string()),
            ("agent", confirmation_ref()),
        ] {
            let engine = engine_with_request("done");
            let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
            verdict["acceptance"] = json!({
                "state": "accepted", "by": by, "at": "2026-12-18T01:00:00Z",
                "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA_A},
                "confirmation_ref": reference
            });
            assert_eq!(
                ingest_value(&engine, &verdict)["acceptance"],
                "pending",
                "{by}"
            );
            assert_eq!(
                facts(&engine, "run-1").unwrap().acceptance,
                "pending",
                "{by}"
            );
        }
    }

    #[test]
    fn a_verdict_whose_evidence_record_does_not_exist_is_unverified() {
        let engine = engine_with_request("done");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["criteria"][0]["evidence_ref"] =
            json!(format!("bee-test-record:.bee/does-not-exist.json#{SHA_A}"));
        let out = ingest_value(&engine, &verdict);
        assert_eq!(out["verification"], "unverified");
        let codes = reason_codes(&out);
        assert!(
            codes.contains(&"dangling_evidence".to_string()),
            "{codes:?}"
        );
        assert!(codes.contains(&"claim_mismatch".to_string()), "{codes:?}");
    }

    #[test]
    fn a_legacy_bee_result_is_stored_as_unverified_and_labelled_legacy() {
        let engine = engine_with_run("working");
        let out = ingest(&engine, "run-1", &legacy_fixture("F01-code-pass")).unwrap();
        assert_eq!(out["verification"], "unverified");
        assert_eq!(out["legacy"], true);
        assert_eq!(out["legacy_verdict"], "verified");
        assert_eq!(out["reasons"][0], LEGACY_V1_REASON);
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.verification, "unverified");
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "working");
    }

    #[test]
    fn re_ingesting_the_same_legacy_result_adds_no_row() {
        let engine = engine_with_run("working");
        let raw = legacy_fixture("F01-code-pass");
        assert_eq!(ingest(&engine, "run-1", &raw).unwrap()["duplicate"], false);
        assert_eq!(ingest(&engine, "run-1", &raw).unwrap()["duplicate"], true);
        assert_eq!(count_rows(&engine), 1);
    }

    #[test]
    fn a_late_legacy_result_on_a_lost_run_is_stored_and_the_run_stays_lost() {
        let engine = engine_with_run("lost");
        let out = ingest(&engine, "run-1", &legacy_fixture("F09-late-result")).unwrap();
        assert_eq!(out["late"], true);
        assert_eq!(count_rows(&engine), 1);
        assert_eq!(engine.get_run("run-1").unwrap().unwrap().status, "lost");
    }

    #[test]
    fn a_run_with_no_result_reads_no_verdict() {
        let engine = engine_with_run("done");
        let facts = facts(&engine, "run-1").unwrap();
        assert_eq!(facts.verification, NO_VERDICT);
        assert_eq!(facts.reasons, json!([NO_VERDICT_REASON]));
        assert_eq!(facts.acceptance, "pending");
        let mut row = json!({});
        decorate(
            &engine,
            &engine.get_run("run-1").unwrap().unwrap(),
            &mut row,
        );
        assert_eq!(row["run_state"], "done");
        assert_eq!(row["verification"], NO_VERDICT);
    }

    #[test]
    fn accept_without_a_verdict_needs_no_override_and_says_so_in_the_note() {
        let engine = engine_with_run("done");
        let out = accept(&engine, "req-1", false).unwrap().unwrap();
        assert_eq!(out["verification"], NO_VERDICT);
        assert_eq!(out["override"], false);
        let row = engine.run_acceptance("run-1").unwrap().unwrap();
        assert_eq!(row.actor, "human");
        assert_eq!(
            row.note.as_deref(),
            Some("accepted with no bee verdict stored")
        );
    }

    fn engine_with_unverified_run() -> Engine {
        let engine = engine_with_run("done");
        let out = ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
        assert_eq!(out["verification"], "unverified");
        engine
    }

    #[test]
    fn accept_is_refused_on_unverified_and_writes_nothing() {
        let engine = engine_with_unverified_run();
        let err = accept(&engine, "req-1", false).unwrap_err().to_string();
        assert!(err.contains("--override-unverified"), "{err}");
        assert!(engine.run_acceptance("run-1").unwrap().is_none());
        assert_eq!(facts(&engine, "run-1").unwrap().acceptance, "pending");
    }

    #[test]
    fn accept_with_override_records_a_human_row_and_the_override_note() {
        let engine = engine_with_unverified_run();
        let out = accept(&engine, "req-1", true).unwrap().unwrap();
        assert_eq!(out["override"], true);
        let row = engine.run_acceptance("run-1").unwrap().unwrap();
        assert_eq!(row.actor, "human");
        assert_eq!(row.state, "accepted");
        assert!(row.note.unwrap().contains("override-unverified"));
    }

    #[test]
    fn accept_on_a_verified_run_needs_no_override() {
        let engine = engine_with_request("done");
        ingest_value(&engine, &verdict_json("ev-1", "2026-12-18T00:00:02Z"));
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
            assert!(fetch_verdict(Path::new("/nonexistent"), bad).is_err());
        }
        assert!(valid_request_id("improve-261218-waggledance-v1:2"));
    }

    #[test]
    fn the_bee_binary_defaults_to_the_project_bin_and_honours_an_override() {
        let root = Path::new("/proj");
        assert_eq!(
            bee_binary_from(None, root),
            PathBuf::from("/proj/.bee/bin/bee")
        );
        assert_eq!(
            bee_binary_from(Some("".into()), root),
            PathBuf::from("/proj/.bee/bin/bee")
        );
        assert_eq!(
            bee_binary_from(Some("/opt/fake-bee".into()), root),
            PathBuf::from("/opt/fake-bee")
        );
    }

    #[cfg(unix)]
    fn fake_bee(name: &str, body: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("wd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("bee");
        std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, script)
    }

    #[cfg(unix)]
    #[test]
    fn show_runs_the_fixed_argv_and_maps_exit_codes() {
        let (dir, script) = fake_bee("show-ok", "printf '%s|' \"$@\"");
        let out = fetch_show(&script, &dir, "req-1").unwrap();
        assert_eq!(
            out,
            BeeAnswer::Verdict("verdict|show|--request-id|req-1|--json|".into())
        );
        std::fs::remove_dir_all(&dir).unwrap();

        let (dir, script) = fake_bee("show-none", "exit 1");
        assert_eq!(
            fetch_show(&script, &dir, "req-1").unwrap(),
            BeeAnswer::NoVerdict
        );
        std::fs::remove_dir_all(&dir).unwrap();

        let (dir, script) = fake_bee("show-bad", "echo boom >&2; exit 3");
        let err = fetch_show(&script, &dir, "req-1").unwrap_err().to_string();
        assert!(err.contains("boom"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    fn verdict_text(answer: BeeAnswer) -> String {
        match answer {
            BeeAnswer::Verdict(raw) => raw,
            other => panic!("{other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_bee_without_the_verdict_command_is_told_apart_from_a_missing_verdict() {
        let request = Request::from_json(&request_json().to_string()).unwrap();
        for code in [1, 2] {
            let (dir, script) = fake_bee(
                &format!("no-command-{code}"),
                &format!(
                    "echo '{{\"error\":\"bee: unknown command\",\"kind\":\"unknown_command\",\"command\":null}}'; exit {code}"
                ),
            );
            assert_eq!(
                fetch_show(&script, &dir, "req-1").unwrap(),
                BeeAnswer::NoCommand,
                "show exit {code}"
            );
            assert_eq!(
                run_check(&script, &dir, &request).unwrap(),
                BeeAnswer::NoCommand,
                "check exit {code}"
            );
        }
    }

    #[test]
    fn a_missing_verdict_command_stores_nothing_and_leaves_the_run_without_a_verdict() {
        let engine = engine_with_run("done");
        let run = engine.get_run("run-1").unwrap().unwrap();
        let out = ingest_answer(&engine, &run, "req-1", BeeAnswer::NoCommand).unwrap();
        assert_eq!(out["ingested"], false);
        assert_eq!(out["ingest_reason"], NO_VERDICT_COMMAND_REASON);
        assert_eq!(out["verification"], NO_VERDICT);
        assert_eq!(out["run_state"], "done");
        assert_eq!(count_rows(&engine), 0);
        assert!(ingest_answer(&engine, &run, "req-1", BeeAnswer::NoVerdict).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_hostile_request_id_never_reaches_the_process() {
        let (dir, script) = fake_bee("show-hostile", "touch ran-marker");
        assert!(fetch_show(&script, &dir, "x; touch pwned").is_err());
        assert!(!dir.join("ran-marker").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn check_writes_the_stored_request_to_a_file_and_runs_the_fixed_argv() {
        let (dir, script) = fake_bee(
            "check-ok",
            "[ \"$1 $2 $3 $5\" = 'verdict check --request --json' ] || exit 9\ncat \"$4\"",
        );
        let request = Request::from_json(&request_json().to_string()).unwrap();
        let out = verdict_text(run_check(&script, &dir, &request).unwrap());
        let echoed: Request = Request::from_json(&out).unwrap();
        assert_eq!(echoed, request);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn check_exit_two_still_yields_json_that_ingests_as_unverified() {
        let engine = engine_with_request("working");
        let mut verdict = verdict_json("ev-1", "2026-12-18T00:00:02Z");
        verdict["schema"] = json!("bee-verdict/9");
        verdict["verification"] = json!("unverified");
        let (dir, script) = fake_bee("check-two", &format!("cat <<'EOF'\n{verdict}\nEOF\nexit 2"));
        let request = Request::from_json(&request_json().to_string()).unwrap();
        let raw = verdict_text(run_check(&script, &dir, &request).unwrap());
        let out = ingest(&engine, "run-1", &raw).unwrap();
        assert_eq!(out["verification"], "unverified");
        assert_eq!(reason_codes(&out), vec!["unknown_schema_version"]);
        std::fs::remove_dir_all(&dir).unwrap();

        let (dir, script) = fake_bee("check-three", "exit 3");
        assert!(run_check(&script, &dir, &request).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

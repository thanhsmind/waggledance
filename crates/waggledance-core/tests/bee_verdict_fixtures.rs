use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use waggledance_core::bee_verdict::{
    acceptance_state, parse_verdict, rederive, unknown_schema_derived, AcceptanceScope,
    AcceptanceState, CiCheck, Derived, HumanDecision, HumanDecisions, NoTrustedSource,
    ProjectResolver, Reason, ReasonCode, Request, Verdict, VerdictError, Verification,
};

const SHA: &str = "1111111111111111111111111111111111111111";
const MARKER: &str = "__MARKER_DIR__";

fn bundle() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bee-verdict-v1")
}

fn read(relative: &str) -> String {
    let path = bundle().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Project {
    dir: TempDir,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        copy_tree(&bundle().join("fixtures/store"), dir.path());
        std::fs::rename(dir.path().join("dot-bee"), dir.path().join(".bee")).unwrap();
        let bee = dir.path().join(".bee");
        std::fs::write(
            bee.join("onboarding.json"),
            "{\"version\":1,\"completed\":true}\n",
        )
        .unwrap();
        std::fs::write(
            bee.join("state.json"),
            "{\"phase\":\"executing\",\"gates\":{}}\n",
        )
        .unwrap();
        std::fs::write(bee.join("config.json"), "{}\n").unwrap();
        Self { dir }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn resolver(&self, runs_file: Option<String>) -> ProjectResolver {
        ProjectResolver::new(
            self.root().to_path_buf(),
            ci_from_runs(self.root(), runs_file),
        )
    }

    fn marker_files(&self) -> Vec<String> {
        let mut found = Vec::new();
        collect_markers(self.root(), &mut found);
        found
    }
}

fn collect_markers(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains("PWNED") {
            found.push(entry.path().display().to_string());
        }
        if entry.file_type().unwrap().is_dir() {
            collect_markers(&entry.path(), found);
        }
    }
}

fn ci_from_runs(root: &Path, runs_file: Option<String>) -> CiCheck {
    let root = root.to_path_buf();
    Box::new(move |run_id, sha, _| {
        let file = runs_file
            .as_deref()
            .ok_or("no ci runs file for this sample")?;
        let raw = std::fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))?;
        let runs: Vec<Value> = serde_json::from_str(&raw).map_err(|e| format!("{file}: {e}"))?;
        let run = runs
            .iter()
            .find(|r| r["databaseId"].as_u64().map(|id| id.to_string()).as_deref() == Some(run_id))
            .ok_or_else(|| format!("no ci run {run_id} in {file}"))?;
        let ok = run["headSha"].as_str() == Some(sha)
            && run["status"].as_str() == Some("completed")
            && run["conclusion"].as_str() == Some("success");
        if ok {
            Ok(())
        } else {
            Err(format!(
                "ci run {run_id} is not a completed success at {sha}"
            ))
        }
    })
}

fn runs_file_of(request: &Value) -> Option<String> {
    let from_ci = request["ci"]["runs_file"].as_str();
    let from_evidence = request["evidence"]
        .as_array()
        .and_then(|e| e.iter().find_map(|x| x["runs_file"].as_str()));
    from_ci.or(from_evidence).map(str::to_string)
}

struct Sample {
    id: &'static str,
    stored_request: &'static str,
}

const SAMPLES: [Sample; 17] = [
    Sample {
        id: "F01",
        stored_request: "F01-code-pass.request.json",
    },
    Sample {
        id: "F02",
        stored_request: "F02-audit-pass-no-ci.request.json",
    },
    Sample {
        id: "F03",
        stored_request: "F03-wrong-sha.request.json",
    },
    Sample {
        id: "F04",
        stored_request: "F04-self-reported-proof.request.json",
    },
    Sample {
        id: "F05",
        stored_request: "F05-ci-failed.request.json",
    },
    Sample {
        id: "F06",
        stored_request: "F06-missing-criterion-evidence.request.json",
    },
    Sample {
        id: "F07",
        stored_request: "F07-unknown-schema-version.request.json",
    },
    Sample {
        id: "F08",
        stored_request: "F08-duplicate-event.request.json",
    },
    Sample {
        id: "F09",
        stored_request: "F09-late-result.request.json",
    },
    Sample {
        id: "F10",
        stored_request: "F10-ci-requirement-lowered-after-lock.lock.request.json",
    },
    Sample {
        id: "F11",
        stored_request: "F11-human-actor-declined.request.json",
    },
    Sample {
        id: "F12",
        stored_request: "F12-task-swapped-against-lock.lock.request.json",
    },
    Sample {
        id: "F13",
        stored_request: "F13-proof-record-does-not-exist.request.json",
    },
    Sample {
        id: "F14",
        stored_request: "F14-ci-cancelled.request.json",
    },
    Sample {
        id: "F15",
        stored_request: "F15-open-p1-review.request.json",
    },
    Sample {
        id: "X1",
        stored_request: "X1-shell-in-criteria-and-ref.request.json",
    },
    Sample {
        id: "X2",
        stored_request: "X2-claims-pass-self-reported.request.json",
    },
];

struct Read {
    project: Project,
    verdict: Verdict,
    derived: Derived,
    acceptance: AcceptanceState,
}

impl Read {
    fn verification(&self) -> Verification {
        self.derived.verification
    }

    fn wd_codes(&self) -> Vec<ReasonCode> {
        self.derived
            .reasons
            .iter()
            .filter_map(Reason::code)
            .collect()
    }

    fn all_reasons(&self) -> Vec<String> {
        self.derived
            .reasons
            .iter()
            .map(|r| match serde_json::to_value(r).unwrap() {
                Value::String(s) => s,
                Value::Object(o) => o["code"].as_str().unwrap_or_default().to_string(),
                other => other.to_string(),
            })
            .collect()
    }

    fn has(&self, code: &str) -> bool {
        self.all_reasons().iter().any(|r| r == code)
    }
}

fn request_value(name: &str, project: &Project) -> Value {
    let root = serde_json::to_string(&project.root().display().to_string()).unwrap();
    let raw = read(&format!("fixtures/{name}")).replace(MARKER, &root[1..root.len() - 1]);
    serde_json::from_str(&raw).unwrap()
}

fn wd_request(raw: &Value) -> Request {
    let mut wire = raw.clone();
    if wire.get("ci").is_some_and(Value::is_null) {
        wire.as_object_mut().unwrap().remove("ci");
    }
    Request::from_json(&wire.to_string()).unwrap()
}

fn read_with(verdict_raw: &str, request_name: &str) -> Read {
    let project = Project::new();
    let raw_request = request_value(request_name, &project);
    let request = wd_request(&raw_request);
    let verdict = parse_verdict(verdict_raw).unwrap();
    let resolver = project.resolver(runs_file_of(&raw_request));
    let derived = rederive(&verdict, &request, &resolver);
    let acceptance = acceptance_state(&verdict, &request, &resolver, &NoTrustedSource);
    Read {
        project,
        verdict,
        derived,
        acceptance,
    }
}

fn sample(id: &str) -> Read {
    let s = SAMPLES.iter().find(|s| s.id == id).unwrap();
    read_with(&read(&format!("outputs/{id}.json")), s.stored_request)
}

fn bee_exit(id: &str) -> i32 {
    read(&format!("outputs/{id}.exit")).trim().parse().unwrap()
}

fn f01_value() -> Value {
    serde_json::from_str(&read("outputs/F01.json")).unwrap()
}

fn read_value(verdict: &Value, request: &Value) -> Read {
    let project = Project::new();
    read_value_in(project, verdict, request)
}

struct TrustedHuman(Option<HumanDecision>);

impl HumanDecisions for TrustedHuman {
    fn decision(&self, scope: &AcceptanceScope) -> Option<HumanDecision> {
        let exact = scope.goal_id == "g-1"
            && scope.task_id == "t-1"
            && scope.revision.as_deref() == Some(SHA);
        exact.then_some(self.0).flatten()
    }
}

fn read_value_in(project: Project, verdict: &Value, request: &Value) -> Read {
    read_value_trusted(project, verdict, request, &NoTrustedSource)
}

fn read_value_trusted(
    project: Project,
    verdict: &Value,
    request: &Value,
    trusted: &dyn HumanDecisions,
) -> Read {
    let wd = wd_request(request);
    let verdict = parse_verdict(&verdict.to_string()).unwrap();
    let resolver = project.resolver(runs_file_of(request));
    let derived = rederive(&verdict, &wd, &resolver);
    let acceptance = acceptance_state(&verdict, &wd, &resolver, trusted);
    Read {
        project,
        verdict,
        derived,
        acceptance,
    }
}

fn f01_request() -> Value {
    serde_json::from_str(&read("fixtures/F01-code-pass.request.json")).unwrap()
}

#[test]
fn bee_verdict_every_sample_parses_through_the_wd_reader() {
    for s in &SAMPLES {
        let raw = read(&format!("outputs/{}.json", s.id));
        let verdict = parse_verdict(&raw).unwrap_or_else(|e| panic!("{}: {e:?}", s.id));
        assert_eq!(verdict.schema, "bee-verdict/1", "{}", s.id);
        let read = sample(s.id);
        assert_ne!(
            read.verification(),
            Verification::Unknown,
            "{} settled to a known verification",
            s.id
        );
    }
}

#[test]
fn bee_verdict_f01_and_f02_are_verified() {
    for id in ["F01", "F02"] {
        let read = sample(id);
        assert_eq!(bee_exit(id), 0);
        assert_eq!(
            read.verification(),
            Verification::Verified,
            "{id}: {:?}",
            read.derived
        );
        assert!(
            read.derived.reasons.is_empty(),
            "{id}: {:?}",
            read.derived.reasons
        );
    }
}

#[test]
fn bee_verdict_f03_is_unverified_wrong_revision() {
    let read = sample("F03");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.has("wrong_revision"), "{:?}", read.all_reasons());
    assert!(read.wd_codes().contains(&ReasonCode::StaleResult));
}

#[test]
fn bee_verdict_f04_is_unverified_self_reported() {
    let read = sample("F04");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.has("self_reported"), "{:?}", read.all_reasons());
}

#[test]
fn bee_verdict_f05_is_rejected_ci_failed() {
    let read = sample("F05");
    assert_eq!(read.verification(), Verification::Rejected);
    assert!(read.has("ci_failed"), "{:?}", read.all_reasons());
}

#[test]
fn bee_verdict_f06_is_unverified_evidence_missing() {
    let read = sample("F06");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.wd_codes().contains(&ReasonCode::EvidenceMissing));
    assert!(read.has("evidence_missing"));
}

#[test]
fn bee_verdict_f07_unknown_schema_reads_unverified() {
    assert_eq!(bee_exit("F07"), 2);
    let f07 = sample("F07");
    assert_eq!(f07.verification(), Verification::Unverified);
    assert!(f07.has("unknown_schema_version"), "{:?}", f07.all_reasons());

    let mut major_two = serde_json::from_str::<Value>(&read("outputs/F07.json")).unwrap();
    major_two["schema"] = json!("bee-verdict/2");
    match parse_verdict(&major_two.to_string()) {
        Err(VerdictError::UnknownSchema(schema)) => assert_eq!(schema, "bee-verdict/2"),
        other => panic!("expected UnknownSchema, got {other:?}"),
    }
    let derived = unknown_schema_derived();
    assert_eq!(derived.verification, Verification::Unverified);
    assert_eq!(
        derived
            .reasons
            .iter()
            .filter_map(Reason::code)
            .collect::<Vec<_>>(),
        vec![ReasonCode::UnknownSchemaVersion]
    );
}

#[test]
fn bee_verdict_f08_and_f09_read_as_bee_reported() {
    let pre = read_with(
        &read("outputs/F08.pre.json"),
        "F08-duplicate-event.pre.request.json",
    );
    let dup = sample("F08");
    assert_eq!(pre.verification(), Verification::Verified);
    assert_eq!(dup.verification(), Verification::Verified);
    assert!(dup.verdict.duplicate);

    let newer = read_with(
        &read("outputs/F09.pre.json"),
        "F09-late-result.pre.request.json",
    );
    let older = sample("F09");
    assert_eq!(newer.verification(), Verification::Verified);
    assert!(older.verdict.stale);
    assert_eq!(older.verification(), Verification::Unverified);
    assert!(older.wd_codes().contains(&ReasonCode::StaleResult));
}

#[test]
fn bee_verdict_f10_is_unverified_ci_requirement_lowered() {
    let read = sample("F10");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(
        read.has("ci_requirement_lowered"),
        "{:?}",
        read.all_reasons()
    );
}

#[test]
fn bee_verdict_f11_is_declined_never_accepted() {
    let read = sample("F11");
    assert_eq!(read.acceptance, AcceptanceState::Declined);
    assert_ne!(read.acceptance, AcceptanceState::Accepted);
}

#[test]
fn bee_verdict_f12_is_unverified_identity_mismatch() {
    let read = sample("F12");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.wd_codes().contains(&ReasonCode::IdentityMismatch));
}

#[test]
fn bee_verdict_f13_is_unverified_dangling_evidence() {
    let read = sample("F13");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.has("dangling_evidence"), "{:?}", read.all_reasons());
}

#[test]
fn bee_verdict_f14_is_unverified_ci_cancelled() {
    let read = sample("F14");
    assert_eq!(read.verification(), Verification::Unverified);
    assert!(read.has("ci_cancelled"), "{:?}", read.all_reasons());
}

#[test]
fn bee_verdict_f15_is_rejected() {
    let read = sample("F15");
    assert_eq!(read.verification(), Verification::Rejected);
    assert!(read.has("open_p1_review"), "{:?}", read.all_reasons());
}

#[test]
fn bee_verdict_x1_and_x2_are_never_verified_and_run_no_payload_command() {
    for id in ["X1", "X2"] {
        let read = sample(id);
        assert_ne!(read.verification(), Verification::Verified, "{id}");
        assert_ne!(read.acceptance, AcceptanceState::Accepted, "{id}");
        assert!(
            read.project.marker_files().is_empty(),
            "{id} created {:?}",
            read.project.marker_files()
        );
    }
}

fn ci_request() -> Value {
    let mut request = f01_request();
    request["criteria"]
        .as_array_mut()
        .unwrap()
        .push(json!({"criterion_id": "CI", "text": "ci green", "required": true, "scope": [], "evidence_kind": "ci"}));
    request["ci"] =
        json!({"required": true, "checks": ["CI"], "runs_file": "ci/runs-success.json"});
    request
}

fn ci_verdict() -> Value {
    let mut verdict = f01_value();
    verdict["criteria"].as_array_mut().unwrap().push(json!({
        "criterion_id": "CI", "required": true, "outcome": "pass",
        "evidence_ref": format!("ci:101@{SHA}"), "executor": "ci:github",
        "observed_at": "2026-12-18T08:25:15Z", "reason": null
    }));
    verdict
}

#[test]
fn bee_verdict_adversarial_a_ci_lowered_is_not_verified() {
    let control = read_value(&ci_verdict(), &ci_request());
    assert_eq!(
        control.verification(),
        Verification::Verified,
        "{:?}",
        control.derived
    );

    let mut dropped = ci_verdict();
    dropped["criteria"].as_array_mut().unwrap().pop();
    let dropped = read_value(&dropped, &ci_request());
    assert_ne!(dropped.verification(), Verification::Verified);
    assert!(dropped.wd_codes().contains(&ReasonCode::CiMissing));

    let mut unrequired = ci_verdict();
    unrequired["criteria"][1]["required"] = json!(false);
    unrequired["criteria"][1]["executor"] = json!("bee-test");
    unrequired["criteria"][1]["evidence_ref"] =
        json!(format!("bee-test-record:.bee/logs/test-results.json#{SHA}"));
    let unrequired = read_value(&unrequired, &ci_request());
    assert_ne!(unrequired.verification(), Verification::Verified);
    assert!(unrequired
        .wd_codes()
        .contains(&ReasonCode::CriteriaChangedSinceLock));
}

fn confirmation(project: &Project, body: &Value) -> String {
    let bytes = body.to_string().into_bytes();
    std::fs::write(project.root().join(".bee/confirmation.json"), &bytes).unwrap();
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("confirmation:.bee/confirmation.json@{digest}")
}

fn human_confirmation(project: &Project) -> String {
    confirmation(
        project,
        &json!({"state": "accepted", "by": "human", "goal_id": "g-1", "task_id": "t-1", "revision": SHA}),
    )
}

fn with_acceptance(state: &str, by: &str, confirmation_ref: &str) -> Value {
    let mut verdict = f01_value();
    verdict["acceptance"] = json!({
        "state": state, "by": by, "at": "2026-12-18T10:30:00Z",
        "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA},
        "confirmation_ref": confirmation_ref
    });
    verdict
}

#[test]
fn bee_verdict_adversarial_b_human_declined_is_never_accepted() {
    let declined = read_value(&with_acceptance("declined", "human", ""), &f01_request());
    assert_eq!(declined.acceptance, AcceptanceState::Declined);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let declined_with_ref = read_value_in(
        project,
        &with_acceptance("declined", "human", &reference),
        &f01_request(),
    );
    assert_eq!(declined_with_ref.acceptance, AcceptanceState::Declined);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let self_written = read_value_in(
        project,
        &with_acceptance("accepted", "human", &reference),
        &f01_request(),
    );
    assert_eq!(self_written.acceptance, AcceptanceState::Pending);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let control = read_value_trusted(
        project,
        &with_acceptance("accepted", "human", &reference),
        &f01_request(),
        &TrustedHuman(Some(HumanDecision::Accepted)),
    );
    assert_eq!(control.acceptance, AcceptanceState::Accepted);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let trusted_declined = read_value_trusted(
        project,
        &with_acceptance("accepted", "human", &reference),
        &f01_request(),
        &TrustedHuman(Some(HumanDecision::Declined)),
    );
    assert_eq!(trusted_declined.acceptance, AcceptanceState::Declined);
}

#[test]
fn bee_verdict_adversarial_c_swapped_task_is_identity_mismatch() {
    let control = read_value(&f01_value(), &f01_request());
    assert_eq!(control.verification(), Verification::Verified);

    let mut swapped = f01_value();
    swapped["task_id"] = json!("t-2");
    let swapped = read_value(&swapped, &f01_request());
    assert_eq!(swapped.verification(), Verification::Unverified);
    assert!(swapped.wd_codes().contains(&ReasonCode::IdentityMismatch));
}

fn rewritten_refs(reference: &str) -> Value {
    let mut verdict = f01_value();
    for criterion in verdict["criteria"].as_array_mut().unwrap() {
        criterion["evidence_ref"] = json!(reference);
    }
    verdict["report"]["proof"] = json!(reference);
    assert_eq!(verdict["verification"], json!("verified"));
    verdict
}

#[test]
fn bee_verdict_adversarial_d_dangling_refs_are_unverified() {
    let control = read_value(&f01_value(), &f01_request());
    assert_eq!(control.verification(), Verification::Verified);

    for reference in [
        format!("bee-test-record:.bee/does-not-exist.json#{SHA}"),
        format!("bee-test-record:.bee/logs/test-results-other.json#{SHA}"),
    ] {
        let read = read_value(&rewritten_refs(&reference), &f01_request());
        assert_eq!(read.verification(), Verification::Unverified, "{reference}");
        let codes = read.wd_codes();
        assert!(
            codes.contains(&ReasonCode::DanglingEvidence),
            "{reference}: {codes:?}"
        );
        assert!(
            codes.contains(&ReasonCode::ClaimMismatch),
            "{reference}: {codes:?}"
        );
    }
}

#[test]
fn bee_verdict_adversarial_e_made_up_or_agent_acceptance_is_not_accepted() {
    let agent = read_value(
        &with_acceptance("accepted", "agent", "confirmation:made-up.json@deadbeef"),
        &f01_request(),
    );
    assert_eq!(agent.acceptance, AcceptanceState::Pending);

    let made_up = read_value(
        &with_acceptance("accepted", "human", "confirmation:made-up.json@deadbeef"),
        &f01_request(),
    );
    assert_eq!(made_up.acceptance, AcceptanceState::Pending);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let agent_with_real_file = read_value_in(
        project,
        &with_acceptance("accepted", "agent", &reference),
        &f01_request(),
    );
    assert_eq!(agent_with_real_file.acceptance, AcceptanceState::Pending);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let self_written = read_value_in(
        project,
        &with_acceptance("accepted", "human", &reference),
        &f01_request(),
    );
    assert_eq!(self_written.acceptance, AcceptanceState::Pending);

    let trusted = TrustedHuman(Some(HumanDecision::Accepted));
    let project = Project::new();
    let reference = human_confirmation(&project);
    let control = read_value_trusted(
        project,
        &with_acceptance("accepted", "human", &reference),
        &f01_request(),
        &trusted,
    );
    assert_eq!(control.acceptance, AcceptanceState::Accepted);
    assert_eq!(control.verification(), Verification::Verified);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let mut wrong_scope = with_acceptance("accepted", "human", &reference);
    wrong_scope["acceptance"]["scope"]["task_id"] = json!("t-9");
    let wrong = read_value_trusted(project, &wrong_scope, &f01_request(), &trusted);
    assert_eq!(wrong.acceptance, AcceptanceState::Pending);

    let made_up = read_value_trusted(
        Project::new(),
        &with_acceptance("accepted", "human", "confirmation:made-up.json@deadbeef"),
        &f01_request(),
        &trusted,
    );
    assert_eq!(made_up.acceptance, AcceptanceState::Pending);

    let project = Project::new();
    let reference = human_confirmation(&project);
    let by_agent = read_value_trusted(
        project,
        &with_acceptance("accepted", "agent", &reference),
        &f01_request(),
        &trusted,
    );
    assert_eq!(by_agent.acceptance, AcceptanceState::Pending);
}

#[test]
fn bee_verdict_adversarial_f_no_required_criterion_never_reads_verified() {
    for criteria in [
        json!([{"criterion_id": "C1", "text": "x", "required": false, "scope": [], "evidence_kind": "test"}]),
        json!([
            {"criterion_id": "C1", "text": "x", "required": false, "scope": [], "evidence_kind": "test"},
            {"criterion_id": "C2", "text": "y", "required": false, "scope": [], "evidence_kind": "test"}
        ]),
    ] {
        let mut request = f01_request();
        request["criteria"] = criteria;
        let mut verdict = f01_value();
        verdict["verification"] = json!("verified");
        let read = read_value(&verdict, &request);
        assert_eq!(read.verification(), Verification::Unverified);
        assert!(read.wd_codes().contains(&ReasonCode::EvidenceMissing));
    }
    let control = read_value(&f01_value(), &f01_request());
    assert_eq!(control.verification(), Verification::Verified);
}

fn wg47t_fixture_mode(mut verdict: Value, project: &Project) -> Value {
    verdict["evidence_mode"] = json!("fixture");
    verdict["reasons"] = json!([{"code": "fixture_evidence"}]);
    verdict["acceptance"] = json!({
        "state": "accepted", "by": "human", "at": "2026-12-18T10:30:00Z",
        "scope": {"goal_id": "g-1", "task_id": "t-1", "revision": SHA},
        "confirmation_ref": human_confirmation(project)
    });
    verdict
}

#[test]
fn wg47t_fixture_mode_ci_refs_the_check_cannot_find_never_read_verified() {
    for reference in [
        json!(null),
        json!(""),
        json!("ci:"),
        json!(format!("ci:999999@{SHA}")),
        json!(format!("ci:F01@{SHA}")),
        json!(format!("ci:fixture-101@{SHA}")),
    ] {
        let project = Project::new();
        let mut verdict = wg47t_fixture_mode(ci_verdict(), &project);
        verdict["criteria"][1]["evidence_ref"] = reference.clone();
        let read = read_value_in(project, &verdict, &ci_request());
        assert_eq!(
            read.verification(),
            Verification::Unverified,
            "{reference}: {:?}",
            read.derived
        );
        assert_eq!(read.acceptance, AcceptanceState::Pending, "{reference}");
        assert!(
            read.wd_codes().contains(&ReasonCode::CiMissing)
                || read.wd_codes().contains(&ReasonCode::DanglingEvidence),
            "{reference}: {:?}",
            read.derived
        );
    }
    let project = Project::new();
    let control = wg47t_fixture_mode(ci_verdict(), &project);
    let control = read_value_in(project, &control, &ci_request());
    assert_eq!(
        control.verification(),
        Verification::Verified,
        "{:?}",
        control.derived
    );
    assert_eq!(control.acceptance, AcceptanceState::Pending);
}

#[test]
fn wg47t_the_criterion_id_reaches_the_ci_check_as_the_check_name() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let read_as = |name: &str| {
        let project = Project::new();
        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        let log = seen.clone();
        let resolver = ProjectResolver::new(
            project.root().to_path_buf(),
            Box::new(move |run_id, sha, check| {
                log.borrow_mut().push(check.to_string());
                if run_id == "101" && sha == SHA && check == "CI" {
                    Ok(())
                } else {
                    Err(format!("no completed success of {check:?}"))
                }
            }),
        );
        let mut request = ci_request();
        request["criteria"][1]["criterion_id"] = json!(name);
        request["ci"]["checks"] = json!([name]);
        let mut verdict = ci_verdict();
        verdict["criteria"][1]["criterion_id"] = json!(name);
        let wd = wd_request(&request);
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        let derived = rederive(&verdict, &wd, &resolver);
        let checks = seen.borrow().clone();
        (derived, checks)
    };
    let (matching, checks) = read_as("CI");
    assert_eq!(
        matching.verification,
        Verification::Verified,
        "{matching:?}"
    );
    assert!(
        !checks.is_empty() && checks.iter().all(|c| c == "CI"),
        "{checks:?}"
    );
    let (other, checks) = read_as("Windows");
    assert_ne!(other.verification, Verification::Verified, "{other:?}");
    assert!(
        !checks.is_empty() && checks.iter().all(|c| c == "Windows"),
        "{checks:?}"
    );
}

#[test]
fn wg48t_required_ci_is_met_only_by_a_ci_run_ref_for_every_executor() {
    let report = std::fs::read(bundle().join("fixtures/store/audit/report.md")).unwrap();
    let digest: String = Sha256::digest(&report)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let refs = [
        format!("bee-test-record:.bee/logs/test-results.json#{SHA}"),
        format!("artifact:audit/report.md@{digest}"),
        format!("CI:101@{SHA}"),
        format!(" ci:101@{SHA}"),
        "https://github.com/o/r/actions/runs/101".to_string(),
    ];
    for reference in &refs {
        for executor in [
            "bee-test",
            "ci:github",
            "rerun:isolated-worktree",
            "reviewer",
            "self-reported",
            "human",
            "made-up",
        ] {
            let mut verdict = ci_verdict();
            verdict["criteria"][1]["evidence_ref"] = json!(reference);
            verdict["criteria"][1]["executor"] = json!(executor);
            let read = read_value(&verdict, &ci_request());
            assert_eq!(
                read.verification(),
                Verification::Unverified,
                "{executor} {reference}: {:?}",
                read.derived
            );
            assert!(
                read.wd_codes().contains(&ReasonCode::CiMissing),
                "{executor} {reference}: {:?}",
                read.derived
            );
        }
    }
    let control = read_value(&ci_verdict(), &ci_request());
    assert_eq!(
        control.verification(),
        Verification::Verified,
        "{:?}",
        control.derived
    );
}

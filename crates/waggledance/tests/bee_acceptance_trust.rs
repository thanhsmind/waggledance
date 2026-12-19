use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use waggledance_core::bee_verdict::Request;
use waggledance_core::domain::{Project, Run};
use waggledance_core::{Config, Engine, SqliteStore};

const RUN: &str = "run-1";
const SHA: &str = "1111111111111111111111111111111111111111";

fn bundle() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../waggledance-core/tests/fixtures/bee-verdict-v1")
}

fn read_json(path: &Path) -> Value {
    let raw = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap()
}

fn f01_request() -> Value {
    read_json(&bundle().join("fixtures/F01-code-pass.request.json"))
}

fn f01_verdict() -> Value {
    read_json(&bundle().join("outputs/F01.json"))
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

fn project_dir() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_tree(&bundle().join("fixtures/store"), dir.path());
    std::fs::rename(dir.path().join("dot-bee"), dir.path().join(".bee")).unwrap();
    dir
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn confirmation_body(goal: &str, task: &str) -> String {
    json!({
        "state": "accepted",
        "by": "human",
        "goal_id": goal,
        "task_id": task,
        "revision": SHA,
    })
    .to_string()
}

fn write_confirmation(project: &Path, goal: &str, task: &str) -> String {
    let relative = format!(".bee/confirmations/{task}@{SHA}.json");
    let path = project.join(&relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body = confirmation_body(goal, task);
    std::fs::write(&path, &body).unwrap();
    format!("confirmation:{relative}@{}", sha256_hex(body.as_bytes()))
}

fn with_acceptance(state: &str, by: &str, task: &str, reference: &str) -> Value {
    let mut verdict = f01_verdict();
    verdict["acceptance"] = json!({
        "state": state,
        "by": by,
        "at": "2026-12-18T12:00:00Z",
        "scope": {"goal_id": "g-1", "task_id": task, "revision": SHA},
        "confirmation_ref": reference,
    });
    verdict
}

struct Wd {
    home: TempDir,
    project: TempDir,
}

impl Wd {
    fn new(request: &Value) -> Self {
        let wd = Self {
            home: tempfile::tempdir().unwrap(),
            project: project_dir(),
        };
        let body =
            serde_json::to_string(&Request::from_json(&request.to_string()).unwrap()).unwrap();
        std::fs::create_dir_all(wd.db().parent().unwrap()).unwrap();
        let engine = Engine::new(SqliteStore::open(&wd.db()).unwrap(), Config::default());
        engine
            .store
            .upsert_project(&Project {
                id: "beehive".into(),
                name: "beehive".into(),
                root_path: wd.project.path().to_path_buf(),
                created_at: "2026-12-18T00:00:00Z".into(),
                last_seen_at: "2026-12-18T00:00:00Z".into(),
                orchestration_enabled: false,
            })
            .unwrap();
        let run = Run {
            id: RUN.into(),
            project_id: "beehive".into(),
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
            .insert_run_with_request(&run, None, request["request_id"].as_str(), None)
            .unwrap();
        engine.set_run_request_body(RUN, &body).unwrap();
        assert!(wd.db().starts_with(wd.home.path()));
        wd
    }

    fn db(&self) -> PathBuf {
        self.home.path().join(".waggledance").join("registry.db")
    }

    fn cli(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_waggledance"))
            .args(args)
            .env("HOME", self.home.path())
            .env("WAGGLEDANCE_HOME", self.home.path().join(".waggledance"))
            .env("WAGGLEDANCE_BEE_BIN", "/nonexistent/bee")
            .env_remove("XDG_CONFIG_HOME")
            .current_dir(self.project.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "waggledance {args:?} exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"))
    }

    fn ingest_and_show(&self, verdict: &Value) -> Value {
        let file = self.home.path().join("verdict.json");
        std::fs::write(&file, verdict.to_string()).unwrap();
        let path = file.display().to_string();
        self.cli(&["result", "ingest", "--run", RUN, "--file", &path]);
        self.cli(&["result", "show", RUN])
    }
}

fn codes(shown: &Value) -> Vec<String> {
    shown["verification_reasons"]
        .as_array()
        .unwrap_or_else(|| panic!("no reasons: {shown}"))
        .iter()
        .filter_map(|r| r["code"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn worker_made_confirmation_by_human_with_exact_scope_reads_pending() {
    let wd = Wd::new(&f01_request());
    let reference = write_confirmation(wd.project.path(), "g-1", "t-1");
    let shown = wd.ingest_and_show(&with_acceptance("accepted", "human", "t-1", &reference));
    assert_eq!(shown["verification"], json!("verified"), "{shown}");
    assert_eq!(shown["acceptance"], json!("pending"), "{shown}");
}

#[test]
fn declined_by_human_reads_declined() {
    let wd = Wd::new(&f01_request());
    let reference = write_confirmation(wd.project.path(), "g-1", "t-1");
    let shown = wd.ingest_and_show(&with_acceptance("declined", "human", "t-1", &reference));
    assert_eq!(shown["acceptance"], json!("declined"), "{shown}");
}

#[test]
fn wrong_scope_reads_pending() {
    let wd = Wd::new(&f01_request());
    let reference = write_confirmation(wd.project.path(), "g-1", "t-2");
    let shown = wd.ingest_and_show(&with_acceptance("accepted", "human", "t-2", &reference));
    assert_eq!(shown["acceptance"], json!("pending"), "{shown}");
}

#[test]
fn fake_ref_missing_file_reads_pending() {
    let wd = Wd::new(&f01_request());
    let digest = sha256_hex(confirmation_body("g-1", "t-1").as_bytes());
    let reference = format!("confirmation:.bee/confirmations/t-1@{SHA}.json@{digest}");
    let shown = wd.ingest_and_show(&with_acceptance("accepted", "human", "t-1", &reference));
    assert_eq!(shown["acceptance"], json!("pending"), "{shown}");
}

#[test]
fn fake_ref_wrong_digest_reads_pending() {
    let wd = Wd::new(&f01_request());
    write_confirmation(wd.project.path(), "g-1", "t-1");
    let reference = format!(
        "confirmation:.bee/confirmations/t-1@{SHA}.json@{}",
        sha256_hex(b"not the file")
    );
    let shown = wd.ingest_and_show(&with_acceptance("accepted", "human", "t-1", &reference));
    assert_eq!(shown["acceptance"], json!("pending"), "{shown}");
}

#[test]
fn accepted_by_agent_reads_pending() {
    let wd = Wd::new(&f01_request());
    let reference = write_confirmation(wd.project.path(), "g-1", "t-1");
    let shown = wd.ingest_and_show(&with_acceptance("accepted", "agent", "t-1", &reference));
    assert_eq!(shown["acceptance"], json!("pending"), "{shown}");
}

#[test]
fn no_required_criterion_claimed_verified_reads_unverified() {
    for criteria in [json!([]), {
        let mut optional = f01_request()["criteria"].clone();
        optional[0]["required"] = json!(false);
        optional
    }] {
        let mut request = f01_request();
        request["criteria"] = criteria;
        let wd = Wd::new(&request);
        let verdict = f01_verdict();
        assert_eq!(verdict["verification"], json!("verified"));
        let shown = wd.ingest_and_show(&verdict);
        assert_eq!(shown["verification"], json!("unverified"), "{shown}");
        assert!(
            codes(&shown).iter().any(|c| c == "evidence_missing"),
            "{shown}"
        );
    }
}

mod library_controls {
    use super::*;
    use waggledance_core::bee_verdict::{
        acceptance_state, parse_verdict, rederive, AcceptanceScope, AcceptanceState,
        EvidenceResolver, HumanDecision, HumanDecisions, ProjectResolver, Verification,
    };

    struct Trusted(HumanDecision);

    impl HumanDecisions for Trusted {
        fn decision(&self, scope: &AcceptanceScope) -> Option<HumanDecision> {
            let exact = scope.goal_id == "g-1"
                && scope.task_id == "t-1"
                && scope.revision.as_deref() == Some(SHA);
            exact.then_some(self.0)
        }
    }

    fn resolver(project: &Path) -> ProjectResolver {
        ProjectResolver::new(
            project.to_path_buf(),
            Box::new(|_, _, _| Err("no ci in this test".into())),
        )
    }

    fn request() -> Request {
        Request::from_json(&f01_request().to_string()).unwrap()
    }

    fn state(project: &Path, verdict: &Value, trusted: &dyn HumanDecisions) -> AcceptanceState {
        let verdict = parse_verdict(&verdict.to_string()).unwrap();
        acceptance_state(&verdict, &request(), &resolver(project), trusted)
    }

    #[test]
    fn worker_made_confirmation_resolves_so_only_trust_is_missing() {
        let project = project_dir();
        let reference = write_confirmation(project.path(), "g-1", "t-1");
        let scope = AcceptanceScope {
            goal_id: "g-1".into(),
            task_id: "t-1".into(),
            revision: Some(SHA.into()),
        };
        assert_eq!(
            resolver(project.path()).confirmation(&reference, &scope),
            Ok(())
        );
    }

    #[test]
    fn trusted_source_accepting_the_exact_scope_reads_accepted() {
        let project = project_dir();
        let reference = write_confirmation(project.path(), "g-1", "t-1");
        let verdict = with_acceptance("accepted", "human", "t-1", &reference);
        assert_eq!(
            state(project.path(), &verdict, &Trusted(HumanDecision::Accepted)),
            AcceptanceState::Accepted
        );
    }

    #[test]
    fn trusted_source_declining_reads_declined() {
        let project = project_dir();
        let reference = write_confirmation(project.path(), "g-1", "t-1");
        let verdict = with_acceptance("accepted", "human", "t-1", &reference);
        assert_eq!(
            state(project.path(), &verdict, &Trusted(HumanDecision::Declined)),
            AcceptanceState::Declined
        );
    }

    #[test]
    fn one_required_passing_criterion_still_reads_verified() {
        let project = project_dir();
        let verdict = parse_verdict(&f01_verdict().to_string()).unwrap();
        let derived = rederive(&verdict, &request(), &resolver(project.path()));
        assert_eq!(derived.verification, Verification::Verified, "{derived:?}");
        assert!(derived.reasons.is_empty(), "{derived:?}");
    }
}

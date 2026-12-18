use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use tempfile::TempDir;
use waggledance_core::bee_verdict::Request;
use waggledance_core::domain::{Project, Run};
use waggledance_core::{Config, Engine, SqliteStore};

const BUNDLE: &str = "../waggledance-core/tests/fixtures/bee-verdict-v1";
const RUN: &str = "run-recheck";
const PROJECT: &str = "beehive";

fn bundle(rel: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(BUNDLE).join(rel);
    assert!(path.exists(), "bundle file missing: {}", path.display());
    path
}

fn read_json(path: &Path) -> Value {
    let raw = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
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

struct Wd {
    home: TempDir,
    project: TempDir,
}

impl Wd {
    fn new(stored_request: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        copy_tree(&bundle("fixtures/store"), project.path());
        std::fs::rename(project.path().join("dot-bee"), project.path().join(".bee")).unwrap();
        let wd = Self { home, project };
        assert!(wd.db().starts_with(wd.home.path()));
        let real_db = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".waggledance/registry.db"))
            .unwrap_or_default();
        assert_ne!(wd.db(), real_db);

        let mut wire = read_json(&bundle(&format!("fixtures/{stored_request}")));
        if wire.get("ci").is_some_and(Value::is_null) {
            wire.as_object_mut().unwrap().remove("ci");
        }
        let request = Request::from_json(&wire.to_string()).unwrap();
        let body = serde_json::to_string(&request).unwrap();
        let engine = wd.engine();
        engine
            .store
            .upsert_project(&Project {
                id: PROJECT.into(),
                name: PROJECT.into(),
                root_path: wd.project.path().to_path_buf(),
                created_at: "2026-12-18T00:00:00Z".into(),
                last_seen_at: "2026-12-18T00:00:00Z".into(),
                orchestration_enabled: false,
            })
            .unwrap();
        let run = Run {
            id: RUN.into(),
            project_id: PROJECT.into(),
            pane_id: "paseo:recheck".into(),
            preset_label: None,
            task: "recheck".into(),
            baseline: String::new(),
            marker: "m".into(),
            status: "working".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated_at: "2026-12-18T00:00:00Z".into(),
        };
        engine
            .insert_run_with_request(&run, None, Some(request.request_id.as_str()), None)
            .unwrap();
        engine.set_run_request_body(RUN, &body).unwrap();
        wd
    }

    fn db(&self) -> PathBuf {
        self.home.path().join(".waggledance").join("registry.db")
    }

    fn engine(&self) -> Engine {
        std::fs::create_dir_all(self.db().parent().unwrap()).unwrap();
        Engine::new(SqliteStore::open(&self.db()).unwrap(), Config::default())
    }

    fn cli(&self, args: &[&str]) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_waggledance"))
            .args(args)
            .env("HOME", self.home.path())
            .env("WAGGLEDANCE_HOME", self.home.path().join(".waggledance"))
            .env("BEEHIVE_CONFIG_DIR", self.project.path().join("global"))
            .env("WAGGLEDANCE_BEE_BIN", self.project.path().join("no-bee"))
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
        assert!(
            self.db().is_file(),
            "temp DB not at {}",
            self.db().display()
        );
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"))
    }

    fn ingest(&self, output: &str) -> Value {
        let path = bundle(&format!("outputs/{output}.json"))
            .display()
            .to_string();
        let out = self.cli(&["result", "ingest", "--run", RUN, "--file", &path, "--full"]);
        eprintln!("WG14R ingest {output} {out}");
        out
    }

    fn show(&self) -> Value {
        self.cli(&["result", "show", RUN, "--full"])
    }

    fn rows(&self) -> i64 {
        self.engine().store.count_run_results(RUN).unwrap()
    }

    fn stale_rows(&self) -> i64 {
        self.engine().store.count_stale_run_results(RUN).unwrap()
    }
}

fn codes(out: &Value) -> Vec<String> {
    out["reasons"]
        .as_array()
        .or_else(|| out["verification_reasons"].as_array())
        .map(|reasons| {
            reasons
                .iter()
                .map(|r| {
                    r["code"]
                        .as_str()
                        .or(r.as_str())
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

fn assert_bee_exit(output: &str, exit: i32) {
    let raw = std::fs::read_to_string(bundle(&format!("outputs/{output}.exit"))).unwrap();
    assert_eq!(raw.trim().parse::<i32>().unwrap(), exit, "{output}.exit");
}

struct Sample {
    output: &'static str,
    stored_request: &'static str,
    bee_exit: i32,
    verification: &'static str,
    reason: Option<&'static str>,
}

const SINGLE: [Sample; 7] = [
    Sample {
        output: "F01",
        stored_request: "F01-code-pass.request.json",
        bee_exit: 0,
        verification: "verified",
        reason: None,
    },
    Sample {
        output: "F02",
        stored_request: "F02-audit-pass-no-ci.request.json",
        bee_exit: 0,
        verification: "verified",
        reason: None,
    },
    Sample {
        output: "F03",
        stored_request: "F03-wrong-sha.request.json",
        bee_exit: 0,
        verification: "unverified",
        reason: Some("wrong_revision"),
    },
    Sample {
        output: "F04",
        stored_request: "F04-self-reported-proof.request.json",
        bee_exit: 0,
        verification: "unverified",
        reason: Some("self_reported"),
    },
    Sample {
        output: "F05",
        stored_request: "F05-ci-failed.request.json",
        bee_exit: 0,
        verification: "rejected",
        reason: None,
    },
    Sample {
        output: "F06",
        stored_request: "F06-missing-criterion-evidence.request.json",
        bee_exit: 0,
        verification: "unverified",
        reason: Some("evidence_missing"),
    },
    Sample {
        output: "F07",
        stored_request: "F07-unknown-schema-version.request.json",
        bee_exit: 2,
        verification: "unverified",
        reason: Some("identity_mismatch"),
    },
];

fn check_single(sample: &Sample) {
    assert_bee_exit(sample.output, sample.bee_exit);
    let wd = Wd::new(sample.stored_request);
    let out = wd.ingest(sample.output);
    let label = sample.output;
    assert_eq!(
        out["verification"],
        json!(sample.verification),
        "{label} ingest {out}"
    );
    assert_ne!(out["acceptance"], json!("accepted"), "{label} ingest {out}");
    assert_eq!(out["duplicate"], json!(false), "{label} ingest {out}");
    assert_eq!(out["stale"], json!(false), "{label} ingest {out}");
    match sample.reason {
        Some(code) => assert!(
            codes(&out).iter().any(|c| c == code),
            "{label} lacks {code}: {out}"
        ),
        None if sample.verification == "verified" => {
            assert!(
                codes(&out).is_empty(),
                "{label} verified with reasons: {out}"
            )
        }
        None => {}
    }
    assert_eq!(wd.rows(), 1, "{label}");
    let shown = wd.show();
    assert_eq!(
        shown["verification"],
        json!(sample.verification),
        "{label} show {shown}"
    );
    assert_eq!(
        shown["acceptance"],
        json!("pending"),
        "{label} show {shown}"
    );
    let expected = read_json(&bundle(&format!(
        "fixtures/{}",
        sample
            .stored_request
            .replace(".request.json", ".expected.json")
    )));
    assert_eq!(
        shown["result"]["raw"]["event_id"], expected["verdict"]["event_id"],
        "{label} show {shown}"
    );
    assert_eq!(
        shown["result"]["bee_claim"], expected["verdict"]["verification"],
        "{label} Bee's claim is carried, not upgraded: {shown}"
    );
}

#[test]
fn wg14r_f01_code_pass_reads_verified() {
    check_single(&SINGLE[0]);
}

#[test]
fn wg14r_f02_audit_pass_without_ci_reads_verified() {
    check_single(&SINGLE[1]);
}

#[test]
fn wg14r_f03_wrong_sha_reads_unverified_wrong_revision() {
    check_single(&SINGLE[2]);
}

#[test]
fn wg14r_f04_self_reported_reads_unverified() {
    check_single(&SINGLE[3]);
}

#[test]
fn wg14r_f05_failed_ci_criterion_reads_rejected() {
    check_single(&SINGLE[4]);
}

#[test]
fn wg14r_f06_missing_criterion_evidence_reads_unverified() {
    check_single(&SINGLE[5]);
}

#[test]
fn wg14r_f07_null_identity_exit2_output_ingests_unverified_identity_mismatch() {
    let raw = read_json(&bundle("outputs/F07.json"));
    for field in ["project", "goal_id", "task_id", "profile"] {
        assert!(
            raw[field].is_null(),
            "F07 {field} is not null in Bee's output"
        );
    }
    check_single(&SINGLE[6]);
}

#[test]
fn wg14r_f08_duplicate_event_stores_one_row() {
    assert_bee_exit("F08.pre", 0);
    assert_bee_exit("F08", 0);
    let wd = Wd::new("F08-duplicate-event.request.json");
    let first = wd.ingest("F08.pre");
    assert_eq!(first["verification"], json!("verified"), "{first}");
    assert_eq!(first["duplicate"], json!(false), "{first}");
    let second = wd.ingest("F08");
    assert_eq!(second["duplicate"], json!(true), "{second}");
    assert_eq!(wd.rows(), 1);
    let shown = wd.show();
    assert_eq!(shown["verification"], json!("verified"), "{shown}");
    assert_eq!(
        shown["result"]["raw"]["event_id"],
        json!("evt-1"),
        "{shown}"
    );
}

fn assert_f09_end_state(wd: &Wd) {
    let expected = read_json(&bundle("fixtures/F09-late-result.expected.json"));
    assert_eq!(wd.rows(), expected["stored_rows"].as_i64().unwrap());
    assert_eq!(wd.stale_rows(), 1, "evt-old must be the one stale row");
    let shown = wd.show();
    assert_eq!(
        shown["result"]["raw"]["event_id"], expected["show_event_id"],
        "evt-new must stay latest: {shown}"
    );
}

#[test]
fn wg14r_f09_old_after_new_stays_stale_and_new_stays_latest() {
    let wd = Wd::new("F09-late-result.request.json");
    let newer = wd.ingest("F09.pre");
    assert_eq!(newer["stale"], json!(false), "{newer}");
    let older = wd.ingest("F09");
    assert_eq!(
        older["stale"],
        json!(true),
        "evt-old after evt-new: {older}"
    );
    assert_ne!(older["verification"], json!("verified"), "{older}");
    assert_f09_end_state(&wd);
}

#[test]
fn wg14r_f09_new_after_old_becomes_latest_and_old_stays_stale() {
    let wd = Wd::new("F09-late-result.request.json");
    let older = wd.ingest("F09");
    assert_eq!(
        older["stale"],
        json!(true),
        "Bee flags evt-old stale: {older}"
    );
    let newer = wd.ingest("F09.pre");
    assert_eq!(newer["stale"], json!(false), "{newer}");
    assert_f09_end_state(&wd);
}

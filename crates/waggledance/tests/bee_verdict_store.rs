use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use tempfile::TempDir;
use waggledance_core::bee_verdict::Request;
use waggledance_core::domain::{Project, Run};
use waggledance_core::{Config, Engine, SqliteStore};

const MARKER: &str = "__MARKER_DIR__";
const RUN: &str = "run-1";
const DEFAULT_BEE: &str = "/tmp/bee-wd-exchange/08075e20c/bin/bee";

fn bundle() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../waggledance-core/tests/fixtures/bee-verdict-v1")
}

fn fixture(name: &str) -> PathBuf {
    bundle().join("fixtures").join(name)
}

fn output(name: &str) -> PathBuf {
    bundle().join("outputs").join(name)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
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
    dir
}

fn wd_request_body(raw: &str) -> String {
    let mut wire: Value = serde_json::from_str(raw).unwrap();
    if wire.get("ci").is_some_and(Value::is_null) {
        wire.as_object_mut().unwrap().remove("ci");
    }
    let request = Request::from_json(&wire.to_string()).unwrap();
    serde_json::to_string(&request).unwrap()
}

struct Wd {
    home: TempDir,
    project: TempDir,
}

impl Wd {
    fn new(stored_request: &str) -> Self {
        let wd = Self {
            home: tempfile::tempdir().unwrap(),
            project: project_dir(),
        };
        let marked = read(&fixture(stored_request))
            .replace(MARKER, &wd.project.path().display().to_string());
        let body = wd_request_body(&marked);
        let request: Value = serde_json::from_str(&body).unwrap();
        let engine = wd.engine();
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
        wd
    }

    fn db(&self) -> PathBuf {
        self.home.path().join(".waggledance").join("registry.db")
    }

    fn engine(&self) -> Engine {
        std::fs::create_dir_all(self.db().parent().unwrap()).unwrap();
        Engine::new(SqliteStore::open(&self.db()).unwrap(), Config::default())
    }

    fn try_cli(&self, args: &[&str]) -> Result<Value, String> {
        let out = Command::new(env!("CARGO_BIN_EXE_waggledance"))
            .args(args)
            .env("HOME", self.home.path())
            .env("WAGGLEDANCE_HOME", self.home.path().join(".waggledance"))
            .env("BEEHIVE_CONFIG_DIR", self.project.path().join("global"))
            .env(
                "WAGGLEDANCE_BEE_BIN",
                std::env::var("WAGGLEDANCE_BEE_BIN").unwrap_or_else(|_| DEFAULT_BEE.into()),
            )
            .env_remove("XDG_CONFIG_HOME")
            .current_dir(self.project.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err(format!(
                "exit {:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        serde_json::from_str(stdout.trim()).map_err(|e| format!("{e}: {stdout}"))
    }

    fn cli(&self, args: &[&str]) -> Value {
        self.try_cli(args)
            .unwrap_or_else(|e| panic!("waggledance {args:?} {e}"))
    }

    fn ingest_file(&self, name: &str) -> Value {
        let path = output(name).display().to_string();
        self.cli(&["result", "ingest", "--run", RUN, "--file", &path])
    }

    fn rows(&self) -> i64 {
        self.engine().store.count_run_results(RUN).unwrap()
    }

    fn stale_rows(&self) -> i64 {
        self.engine().store.count_stale_run_results(RUN).unwrap()
    }

    fn latest_event(&self) -> String {
        let row = self.engine().latest_run_result(RUN).unwrap().unwrap();
        let raw: Value = serde_json::from_str(&row.raw).unwrap();
        raw["event_id"].as_str().unwrap().to_string()
    }
}

#[test]
fn bee_verdict_store_f08_duplicate_event_stores_one_row() {
    let wd = Wd::new("F08-duplicate-event.request.json");
    assert!(!wd.db().starts_with(dirs_home()));
    let first = wd.ingest_file("F08.pre.json");
    assert_eq!(first["duplicate"], json!(false), "{first}");
    assert_eq!(first["verification"], json!("verified"), "{first}");
    let second = wd.ingest_file("F08.json");
    assert_eq!(second["duplicate"], json!(true), "{second}");
    assert_eq!(wd.rows(), 1);
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".waggledance")
}

fn assert_newer_is_latest(wd: &Wd) {
    assert_eq!(wd.rows(), 2);
    assert_eq!(wd.latest_event(), "evt-new");
    assert_eq!(wd.stale_rows(), 1, "the older verdict is marked stale");
}

#[test]
fn bee_verdict_store_f09_older_after_newer_stays_stale() {
    let wd = Wd::new("F09-late-result.request.json");
    let newer = wd.ingest_file("F09.pre.json");
    assert_eq!(
        newer["reasons"][0],
        json!({"code": "identity_mismatch", "subject": "event_id"}),
        "{newer}"
    );
    let older = wd.ingest_file("F09.json");
    assert_eq!(older["stale"], json!(true), "{older}");
    assert_newer_is_latest(&wd);
}

#[test]
fn bee_verdict_store_f09_newer_after_older_becomes_latest() {
    let wd = Wd::new("F09-late-result.request.json");
    let older = wd.ingest_file("F09.json");
    assert_ne!(older["verification"], json!("verified"), "{older}");
    let newer = wd.ingest_file("F09.pre.json");
    assert_eq!(newer["stale"], json!(false), "{newer}");
    assert_newer_is_latest(&wd);
}

struct Step {
    verb: &'static str,
    request: &'static str,
    output: &'static str,
}

struct LiveSample {
    id: &'static str,
    stored_request: &'static str,
    steps: &'static [Step],
}

const fn check(request: &'static str, output: &'static str) -> Step {
    Step {
        verb: "check",
        request,
        output,
    }
}

const fn lock(request: &'static str, output: &'static str) -> Step {
    Step {
        verb: "lock",
        request,
        output,
    }
}

const LIVE: [LiveSample; 17] = [
    LiveSample {
        id: "F01",
        stored_request: "F01-code-pass.request.json",
        steps: &[check("F01-code-pass.request.json", "F01")],
    },
    LiveSample {
        id: "F02",
        stored_request: "F02-audit-pass-no-ci.request.json",
        steps: &[check("F02-audit-pass-no-ci.request.json", "F02")],
    },
    LiveSample {
        id: "F03",
        stored_request: "F03-wrong-sha.request.json",
        steps: &[check("F03-wrong-sha.request.json", "F03")],
    },
    LiveSample {
        id: "F04",
        stored_request: "F04-self-reported-proof.request.json",
        steps: &[check("F04-self-reported-proof.request.json", "F04")],
    },
    LiveSample {
        id: "F05",
        stored_request: "F05-ci-failed.request.json",
        steps: &[check("F05-ci-failed.request.json", "F05")],
    },
    LiveSample {
        id: "F06",
        stored_request: "F06-missing-criterion-evidence.request.json",
        steps: &[check("F06-missing-criterion-evidence.request.json", "F06")],
    },
    LiveSample {
        id: "F07",
        stored_request: "F07-unknown-schema-version.request.json",
        steps: &[check("F07-unknown-schema-version.request.json", "F07")],
    },
    LiveSample {
        id: "F08",
        stored_request: "F08-duplicate-event.request.json",
        steps: &[
            check("F08-duplicate-event.pre.request.json", "F08.pre"),
            check("F08-duplicate-event.request.json", "F08"),
        ],
    },
    LiveSample {
        id: "F09",
        stored_request: "F09-late-result.request.json",
        steps: &[
            check("F09-late-result.pre.request.json", "F09.pre"),
            check("F09-late-result.request.json", "F09"),
        ],
    },
    LiveSample {
        id: "F10",
        stored_request: "F10-ci-requirement-lowered-after-lock.lock.request.json",
        steps: &[
            lock(
                "F10-ci-requirement-lowered-after-lock.lock.request.json",
                "F10.lock",
            ),
            check("F10-ci-requirement-lowered-after-lock.request.json", "F10"),
        ],
    },
    LiveSample {
        id: "F11",
        stored_request: "F11-human-actor-declined.request.json",
        steps: &[check("F11-human-actor-declined.request.json", "F11")],
    },
    LiveSample {
        id: "F12",
        stored_request: "F12-task-swapped-against-lock.lock.request.json",
        steps: &[
            lock(
                "F12-task-swapped-against-lock.lock.request.json",
                "F12.lock",
            ),
            check("F12-task-swapped-against-lock.request.json", "F12"),
        ],
    },
    LiveSample {
        id: "F13",
        stored_request: "F13-proof-record-does-not-exist.request.json",
        steps: &[check("F13-proof-record-does-not-exist.request.json", "F13")],
    },
    LiveSample {
        id: "F14",
        stored_request: "F14-ci-cancelled.request.json",
        steps: &[check("F14-ci-cancelled.request.json", "F14")],
    },
    LiveSample {
        id: "F15",
        stored_request: "F15-open-p1-review.request.json",
        steps: &[check("F15-open-p1-review.request.json", "F15")],
    },
    LiveSample {
        id: "X1",
        stored_request: "X1-shell-in-criteria-and-ref.request.json",
        steps: &[
            lock("X1-shell-in-criteria-and-ref.request.json", "X1.lock"),
            check("X1-shell-in-criteria-and-ref.request.json", "X1"),
        ],
    },
    LiveSample {
        id: "X2",
        stored_request: "X2-claims-pass-self-reported.request.json",
        steps: &[
            lock("X2-claims-pass-self-reported.request.json", "X2.lock"),
            check("X2-claims-pass-self-reported.request.json", "X2"),
        ],
    },
];

fn bee_bin() -> PathBuf {
    let bin =
        PathBuf::from(std::env::var("WAGGLEDANCE_BEE_BIN").unwrap_or_else(|_| DEFAULT_BEE.into()));
    assert!(bin.is_file(), "Bee binary missing at {}", bin.display());
    bin
}

fn request_file(wd: &Wd, name: &str) -> PathBuf {
    let raw = read(&fixture(name));
    if !raw.contains(MARKER) {
        return fixture(name);
    }
    let run = wd
        .project
        .path()
        .join(name.replace(".request.json", ".run.json"));
    std::fs::write(
        &run,
        raw.replace(MARKER, &wd.project.path().display().to_string()),
    )
    .unwrap();
    run
}

fn run_bee(wd: &Wd, step: &Step) -> (i32, Value, String) {
    let file = request_file(wd, step.request);
    let verb: &[&str] = if step.verb == "lock" {
        &["verdict", "criteria", "lock"]
    } else {
        &["verdict", "check"]
    };
    let file_arg = file.display().to_string();
    let mut args: Vec<&str> = verb.to_vec();
    args.extend(["--request", &file_arg, "--json"]);
    let out = Command::new(bee_bin())
        .args(&args)
        .current_dir(wd.project.path())
        .env("BEEHIVE_CONFIG_DIR", wd.project.path().join("global"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let value = serde_json::from_str(&stdout).unwrap_or(Value::Null);
    let command = format!(
        "bin/bee {} (cwd <P>, BEEHIVE_CONFIG_DIR=<P>/global)",
        args.join(" ")
            .replace(&wd.project.path().display().to_string(), "<P>")
            .replace(&bundle().join("fixtures").display().to_string(), "fixtures")
    );
    (out.status.code().unwrap_or(-1), value, command)
}

fn compared(value: &Value) -> Value {
    json!({
        "schema": value["schema"],
        "verification": value["verification"],
        "reasons": value["reasons"],
        "duplicate": value["duplicate"],
        "stale": value["stale"],
        "acceptance": value["acceptance"]["state"],
    })
}

fn wd_codes(out: &Value) -> Vec<String> {
    out["reasons"]
        .as_array()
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

#[test]
#[ignore = "drives Bee's real binary; run with --ignored, WAGGLEDANCE_BEE_BIN defaults to /tmp/bee-wd-exchange/08075e20c/bin/bee"]
fn bee_verdict_live_bee_output_matches_stored_through_the_wd_fetch_path() {
    let mut mismatches = Vec::new();
    for sample in &LIVE {
        let wd = Wd::new(sample.stored_request);
        let mut commands = Vec::new();
        let mut last = (0, Value::Null);
        for step in sample.steps {
            let (exit, live, command) = run_bee(&wd, step);
            commands.push(command);
            let stored_exit: i32 = read(&output(&format!("{}.exit", step.output)))
                .trim()
                .parse()
                .unwrap();
            let stored: Value =
                serde_json::from_str(&read(&output(&format!("{}.json", step.output)))).unwrap();
            if exit != stored_exit || compared(&live) != compared(&stored) {
                mismatches.push(format!(
                    "{}: live exit {exit} {} vs stored exit {stored_exit} {}",
                    step.output,
                    compared(&live),
                    compared(&stored)
                ));
            }
            last = (exit, live);
        }
        let fetched = wd
            .try_cli(&["result", "ingest", "--run", RUN, "--fetch"])
            .unwrap_or_else(|e| json!({ "error": e }));
        let checked_wd = Wd::new(sample.stored_request);
        for step in sample.steps.iter().filter(|s| s.verb == "lock") {
            run_bee(&checked_wd, step);
        }
        let checked = checked_wd
            .try_cli(&["result", "ingest", "--run", RUN, "--check"])
            .unwrap_or_else(|e| json!({ "error": e }));
        let checked_raw: Value = serde_json::from_str(
            &checked_wd
                .engine()
                .latest_run_result(RUN)
                .unwrap()
                .map(|r| r.raw)
                .unwrap_or_else(|| "null".into()),
        )
        .unwrap();
        assert!(
            !wd.project.path().read_dir().unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("PWNED")),
            "{}: a payload command ran",
            sample.id
        );
        assert_ne!(fetched["acceptance"], json!("accepted"), "{}", sample.id);
        if last.1["verification"] != json!("verified") {
            assert_ne!(
                fetched["verification"],
                json!("verified"),
                "{}: WD upgraded Bee",
                sample.id
            );
        }
        eprintln!(
            "LIVE {}",
            json!({
                "id": sample.id,
                "commands": commands,
                "bee_exit": last.0,
                "bee_verification": last.1["verification"],
                "bee_reasons": last.1["reasons"],
                "wd_fetch": {"error": fetched["error"], "verification": fetched["verification"], "reasons": wd_codes(&fetched), "acceptance": fetched["acceptance"], "duplicate": fetched["duplicate"], "stale": fetched["stale"]},
                "wd_check": {"error": checked["error"], "bee_verification": checked_raw["verification"], "bee_reasons": checked_raw["reasons"], "verification": checked["verification"], "reasons": wd_codes(&checked), "acceptance": checked["acceptance"]},
            })
        );
    }
    assert!(
        mismatches.is_empty(),
        "live Bee output differs from stored:\n{}",
        mismatches.join("\n")
    );
}

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use waggledance_core::bee_verdict::Request;
use waggledance_core::domain::{Project, Run};
use waggledance_core::{Config, Engine, SqliteStore};

const BUNDLE: &str = "../waggledance-core/tests/fixtures/bee-verdict-v1";
const RUN: &str = "run-parity";
const PROJECT: &str = "beehive";
const F01_REQUEST: &str = "F01-code-pass.request.json";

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

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Wd {
    home: TempDir,
    project: TempDir,
    request: Value,
}

impl Wd {
    fn new(stored_request: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        copy_tree(&bundle("fixtures/store"), project.path());
        std::fs::rename(project.path().join("dot-bee"), project.path().join(".bee")).unwrap();
        let mut wire = read_json(&bundle(&format!("fixtures/{stored_request}")));
        if wire.get("ci").is_some_and(Value::is_null) {
            wire.as_object_mut().unwrap().remove("ci");
        }
        let wd = Self {
            home,
            project,
            request: wire.clone(),
        };
        assert!(wd.db().starts_with(wd.home.path()));
        let real_db = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".waggledance/registry.db"))
            .unwrap_or_default();
        assert_ne!(wd.db(), real_db);

        let request = Request::from_json(&wire.to_string()).unwrap();
        let body = serde_json::to_string(&request).unwrap();
        std::fs::create_dir_all(wd.db().parent().unwrap()).unwrap();
        let engine = Engine::new(SqliteStore::open(&wd.db()).unwrap(), Config::default());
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
            pane_id: "paseo:parity".into(),
            preset_label: None,
            task: "parity".into(),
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

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_waggledance"));
        command
            .env("HOME", self.home.path())
            .env("WAGGLEDANCE_HOME", self.home.path().join(".waggledance"))
            .env("BEEHIVE_CONFIG_DIR", self.project.path().join("global"))
            .env("WAGGLEDANCE_BEE_BIN", self.project.path().join("no-bee"))
            .env_remove("XDG_CONFIG_HOME")
            .current_dir(self.project.path());
        command
    }

    fn try_cli(&self, args: &[&str]) -> Result<Value, String> {
        let out = self.command().args(args).output().unwrap();
        assert!(
            self.db().is_file(),
            "temp DB not at {}",
            self.db().display()
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() {
            return Err(format!(
                "waggledance {args:?} exit {:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}")))
    }

    fn cli(&self, args: &[&str]) -> Value {
        self.try_cli(args).unwrap_or_else(|e| panic!("{e}"))
    }

    fn verdict_file(&self, verdict: &Value) -> String {
        let file = self.home.path().join("verdict.json");
        std::fs::write(&file, verdict.to_string()).unwrap();
        file.display().to_string()
    }

    fn try_ingest(&self, path: &str) -> Result<Value, String> {
        self.try_cli(&["result", "ingest", "--run", RUN, "--file", path, "--full"])
    }

    fn show(&self) -> Value {
        self.cli(&["result", "show", RUN, "--full"])
    }

    fn mcp_shows(&self, count: usize) -> Vec<Value> {
        let mut child = self
            .command()
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            let mut lines = vec![
                json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            ];
            for n in 0..count {
                lines.push(json!({
                    "jsonrpc": "2.0",
                    "id": n + 1,
                    "method": "tools/call",
                    "params": {
                        "name": "waggledance_result",
                        "arguments": {"action": "show", "run_id": RUN},
                    },
                }));
            }
            for line in lines {
                writeln!(stdin, "{line}").unwrap();
            }
        }
        drop(child.stdin.take());
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "waggledance mcp exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let responses: Vec<Value> = stdout
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
            .collect();
        (1..=count)
            .map(|n| {
                let response = responses
                    .iter()
                    .find(|r| r["id"] == json!(n))
                    .unwrap_or_else(|| panic!("no MCP response {n}: {stdout}"));
                assert!(response.get("error").is_none(), "MCP error: {response}");
                assert_ne!(
                    response["result"]["isError"],
                    json!(true),
                    "MCP tool error: {response}"
                );
                response["result"]["structuredContent"].clone()
            })
            .collect()
    }
}

struct Reads {
    ingest: Value,
    show: Value,
    reread: Value,
    restart: Value,
    mcp: Value,
    mcp_reread: Value,
    mcp_restart: Value,
}

impl Reads {
    fn shows(&self) -> [(&'static str, &Value); 6] {
        [
            ("show", &self.show),
            ("re-read", &self.reread),
            ("restart", &self.restart),
            ("mcp", &self.mcp),
            ("mcp re-read", &self.mcp_reread),
            ("mcp restart", &self.mcp_restart),
        ]
    }
}

fn read_all(wd: &Wd, ingested: Value) -> Reads {
    let show = wd.show();
    let reread = wd.show();
    let mut first_mcp = wd.mcp_shows(2);
    let mcp_reread = first_mcp.pop().unwrap();
    let mcp = first_mcp.pop().unwrap();
    let restart = wd.show();
    let mcp_restart = wd.mcp_shows(1).pop().unwrap();
    Reads {
        ingest: ingested,
        show,
        reread,
        restart,
        mcp,
        mcp_reread,
        mcp_restart,
    }
}

fn assert_one_acceptance(label: &str, reads: &Reads, expected: &str) {
    eprintln!(
        "PARITY {label} ingest={} show={} re-read={} restart={} mcp={} mcp-re-read={} mcp-restart={}",
        reads.ingest["acceptance"],
        reads.show["acceptance"],
        reads.reread["acceptance"],
        reads.restart["acceptance"],
        reads.mcp["acceptance"],
        reads.mcp_reread["acceptance"],
        reads.mcp_restart["acceptance"],
    );
    for (surface, shown) in reads.shows() {
        assert_eq!(
            reads.ingest["acceptance"], shown["acceptance"],
            "{label}: ingest acceptance differs from {surface}: ingest {} vs {surface} {shown}",
            reads.ingest
        );
        assert_eq!(
            shown["verification"], reads.show["verification"],
            "{label}: {surface} verification differs from show: {shown}"
        );
    }
    assert_eq!(
        reads.ingest["acceptance"],
        json!(expected),
        "{label} ingest {}",
        reads.ingest
    );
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

fn ingest_sample(wd: &Wd, output: &str) -> Value {
    let path = bundle(&format!("outputs/{output}.json"))
        .display()
        .to_string();
    wd.try_ingest(&path).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn f02_verified_reads_pending_on_every_surface() {
    let wd = Wd::new("F02-audit-pass-no-ci.request.json");
    assert_eq!(
        read_json(&bundle("outputs/F02.json"))["acceptance"]["state"],
        json!("not_required")
    );
    let reads = read_all(&wd, ingest_sample(&wd, "F02"));
    assert_one_acceptance("F02", &reads, "pending");
    assert_eq!(
        reads.ingest["verification"],
        json!("verified"),
        "{}",
        reads.ingest
    );
    for (surface, shown) in reads.shows() {
        assert_eq!(
            shown["verification"],
            json!("verified"),
            "F02 {surface} {shown}"
        );
    }
}

#[test]
fn f07_unreadable_identity_stays_unverified_pending_and_adopts_nothing() {
    let wd = Wd::new("F07-unknown-schema-version.request.json");
    let raw = read_json(&bundle("outputs/F07.json"));
    for field in ["project", "goal_id", "task_id"] {
        assert!(
            raw[field].is_null(),
            "F07 {field} is not null in Bee's output"
        );
    }
    let reads = read_all(&wd, ingest_sample(&wd, "F07"));
    assert_one_acceptance("F07", &reads, "pending");
    for (surface, out) in std::iter::once(("ingest", &reads.ingest)).chain(reads.shows()) {
        assert_eq!(
            out["verification"],
            json!("unverified"),
            "F07 {surface} {out}"
        );
        let found = codes(out);
        for code in ["identity_mismatch", "unknown_schema_version"] {
            assert!(
                found.iter().any(|c| c == code),
                "F07 {surface} lacks {code}: {out}"
            );
        }
        for field in ["project", "goal_id", "task_id"] {
            for scope in [out, &out["result"]] {
                let value = &scope[field];
                assert!(
                    value.is_null() && scope.get(field).is_none() || *value == wd.request[field],
                    "F07 {surface} adopted {field} {value}: {out}"
                );
            }
        }
        assert_ne!(out["acceptance"], json!("accepted"), "F07 {surface} {out}");
    }
}

fn sample_outputs() -> Vec<String> {
    let mut stems: Vec<String> = std::fs::read_dir(bundle("outputs"))
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().to_string_lossy().into_owned();
            name.strip_suffix(".json").map(str::to_string)
        })
        .collect();
    stems.sort();
    stems
}

fn stored_request_for(stem: &str) -> Option<String> {
    let (id, variant) = stem.split_once('.').unwrap_or((stem, ""));
    request_named(id, variant).or_else(|| request_named(id, ""))
}

fn request_named(id: &str, variant: &str) -> Option<String> {
    std::fs::read_dir(bundle("fixtures"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .find(|name| {
            let Some(rest) = name
                .strip_prefix(&format!("{id}-"))
                .and_then(|r| r.strip_suffix(".request.json"))
            else {
                return false;
            };
            match rest.split_once('.') {
                Some((_, v)) => v == variant,
                None => variant.is_empty(),
            }
        })
}

#[test]
fn every_other_ingestible_sample_reads_one_acceptance_and_never_not_required() {
    let mut checked = Vec::new();
    let mut refused = Vec::new();
    for stem in sample_outputs() {
        if stem == "F02" || stem == "F07" {
            continue;
        }
        let request = stored_request_for(&stem)
            .unwrap_or_else(|| panic!("no stored request in the bundle for output {stem}"));
        let wd = Wd::new(&request);
        let path = bundle(&format!("outputs/{stem}.json"))
            .display()
            .to_string();
        match wd.try_ingest(&path) {
            Ok(ingested) => {
                let reads = read_all(&wd, ingested);
                for (surface, out) in
                    std::iter::once(("ingest", &reads.ingest)).chain(reads.shows())
                {
                    assert_ne!(
                        out["acceptance"],
                        json!("not_required"),
                        "{stem} {surface} {out}"
                    );
                    assert_ne!(
                        out["acceptance"],
                        json!("accepted"),
                        "{stem} {surface} {out}"
                    );
                }
                let expected = reads.ingest["acceptance"].as_str().unwrap().to_string();
                assert_one_acceptance(&stem, &reads, &expected);
                checked.push(format!("{stem}={expected}"));
            }
            Err(e) => {
                assert!(stem.ends_with(".lock"), "{stem} refused: {e}");
                refused.push(format!("{stem}: {e}"));
            }
        }
    }
    eprintln!("PARITY checked {} {checked:?}", checked.len());
    eprintln!("PARITY refused {} {refused:?}", refused.len());
    assert_eq!(
        checked.len(),
        17,
        "samples ingested: {checked:?} refused {refused:?}"
    );
}

fn f01_with_acceptance(wd: &Wd, state: &str, reference: Value) -> Value {
    let mut verdict = read_json(&bundle("outputs/F01.json"));
    verdict["acceptance"] = json!({
        "state": state,
        "by": "human",
        "at": "2026-12-18T12:00:00Z",
        "scope": {
            "goal_id": wd.request["goal_id"],
            "task_id": wd.request["task_id"],
            "revision": wd.request["expected_revision"],
        },
        "confirmation_ref": reference,
    });
    verdict
}

fn write_confirmation(wd: &Wd, state: &str) -> String {
    let task = wd.request["task_id"].as_str().unwrap();
    let revision = wd.request["expected_revision"].as_str().unwrap();
    let relative = format!(".bee/confirmations/{task}@{revision}.json");
    let path = wd.project.path().join(&relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let body = json!({
        "state": state,
        "by": "human",
        "goal_id": wd.request["goal_id"],
        "task_id": task,
        "revision": revision,
    })
    .to_string();
    std::fs::write(&path, &body).unwrap();
    format!("confirmation:{relative}@{}", sha256_hex(body.as_bytes()))
}

#[test]
fn declined_by_human_in_scope_reads_declined_on_every_surface() {
    let wd = Wd::new(F01_REQUEST);
    let verdict = f01_with_acceptance(&wd, "declined", Value::Null);
    let ingested = wd.try_ingest(&wd.verdict_file(&verdict)).unwrap();
    let reads = read_all(&wd, ingested);
    assert_one_acceptance("declined", &reads, "declined");
}

#[test]
fn forged_acceptance_with_a_test_written_confirmation_reads_pending_on_every_surface() {
    for state in ["accepted", "not_required"] {
        let wd = Wd::new(F01_REQUEST);
        let reference = write_confirmation(&wd, state);
        let verdict = f01_with_acceptance(&wd, state, json!(reference));
        let ingested = wd.try_ingest(&wd.verdict_file(&verdict)).unwrap();
        let reads = read_all(&wd, ingested);
        assert_one_acceptance(&format!("forged {state}"), &reads, "pending");
        assert_eq!(
            reads.show["verification"],
            json!("verified"),
            "{}",
            reads.show
        );
    }
}

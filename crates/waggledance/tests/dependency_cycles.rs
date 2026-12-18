use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct Sandbox {
    _dir: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    project: String,
}

fn wd(s_home: &PathBuf, data: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_waggledance"))
        .env("HOME", s_home)
        .env("USERPROFILE", s_home)
        .env("WAGGLEDANCE_HOME", data)
        .env_remove("WAGGLEDANCE_ROLE")
        .env_remove("WAGGLEDANCE_RUN_ID")
        .env_remove("PASEO_AGENT_ID")
        .env_remove("PASEO_HOME")
        .env_remove("BEEHIVE_CONFIG_DIR")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::null())
        .args(args)
        .output()
        .unwrap()
}

fn ok_json(out: Output) -> Value {
    assert!(
        out.status.success(),
        "exit {:?}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn sandbox() -> Sandbox {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let data = home.join("wd-data");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(data.join("config.toml"), "[paseo]\nenabled = true\n").unwrap();
    let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["init", "-q"])
        .output()
        .unwrap();
    assert!(out.status.success(), "git init: {out:?}");
    let reg = ok_json(wd(
        &home,
        &data,
        &["register", repo.to_str().unwrap(), "--json"],
    ));
    let project = reg["project_id"].as_str().unwrap().to_string();
    Sandbox {
        _dir: dir,
        home,
        data,
        project,
    }
}

impl Sandbox {
    fn dispatch(&self, request: &str, deps: &[&str]) -> Output {
        let mut args = vec![
            "dispatch",
            "--project",
            &self.project,
            "--leader",
            "--task",
            "t",
            "--request-id",
            request,
        ];
        for dep in deps {
            args.push("--depends-on");
            args.push(dep);
        }
        wd(&self.home, &self.data, &args)
    }

    fn accepted(&self, request: &str, deps: &[&str]) -> Value {
        ok_json(self.dispatch(request, deps))
    }

    fn refused(&self, request: &str, deps: &[&str]) -> String {
        let out = self.dispatch(request, deps);
        assert!(
            !out.status.success(),
            "expected a refusal\nstdout: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn run_ids(&self) -> Vec<String> {
        let runs = ok_json(wd(
            &self.home,
            &self.data,
            &["runs", "--project", &self.project, "--limit", "100"],
        ));
        let mut ids: Vec<String> = runs["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    }

    fn deps_of(&self, run_id: &str) -> Vec<String> {
        let shown = ok_json(wd(&self.home, &self.data, &["runs", "show", run_id]));
        let mut deps: Vec<String> = shown["runs"][0]["depends_on"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["run_id"].as_str().unwrap().to_string())
            .collect();
        deps.sort();
        deps
    }
}

fn run_id(answer: &Value) -> String {
    answer["run_id"].as_str().unwrap().to_string()
}

#[test]
fn a_four_hop_cycle_by_request_id_is_refused_and_writes_no_run_or_edge() {
    let s = sandbox();
    let a = run_id(&s.accepted("req-a", &[]));
    let b = run_id(&s.accepted("req-b", &["req-a"]));
    let c = run_id(&s.accepted("req-c", &["req-b"]));
    let d = run_id(&s.accepted("req-d", &["req-c"]));
    let before = s.run_ids();
    assert_eq!(before.len(), 4);
    let refusal = s.refused("req-a", &["req-d"]);
    assert!(refusal.contains("cycle"), "{refusal}");
    assert_eq!(s.run_ids(), before);
    assert!(s.deps_of(&a).is_empty());
    assert_eq!(s.deps_of(&b), vec![a.clone()]);
    assert_eq!(s.deps_of(&c), vec![b]);
    assert_eq!(s.deps_of(&d), vec![c]);
}

#[test]
fn a_replay_whose_depends_on_closes_a_cycle_is_refused_even_beside_a_valid_dependency() {
    let s = sandbox();
    let x = run_id(&s.accepted("req-x", &[]));
    let a = run_id(&s.accepted("req-a", &[]));
    let b = run_id(&s.accepted("req-b", &["req-a"]));
    let before = s.run_ids();
    let refusal = s.refused("req-a", &["req-x", "req-b"]);
    assert!(refusal.contains("cycle"), "{refusal}");
    let refusal = s.refused("req-a", &[&b]);
    assert!(refusal.contains("cycle"), "{refusal}");
    assert_eq!(s.run_ids(), before);
    assert!(s.deps_of(&a).is_empty());
    assert!(s.deps_of(&x).is_empty());
    assert_eq!(s.deps_of(&b), vec![a]);
}

#[test]
fn an_identical_replay_returns_the_same_run_id() {
    let s = sandbox();
    s.accepted("req-a", &[]);
    let first = s.accepted("req-b", &["req-a"]);
    assert_eq!(first["duplicate"], false, "{first}");
    let before = s.run_ids();
    let again = s.accepted("req-b", &["req-a"]);
    assert_eq!(again["duplicate"], true, "{again}");
    assert_eq!(run_id(&again), run_id(&first));
    assert!(again.get("depends_on_ignored").is_none(), "{again}");
    assert_eq!(s.run_ids(), before);
}

#[test]
fn a_diamond_is_accepted_with_both_edges() {
    let s = sandbox();
    let a = run_id(&s.accepted("req-a", &[]));
    let b = run_id(&s.accepted("req-b", &["req-a"]));
    let c = run_id(&s.accepted("req-c", &["req-a"]));
    let d = s.accepted("req-d", &["req-b", "req-c"]);
    assert_eq!(d["duplicate"], false, "{d}");
    let mut want = vec![b, c];
    want.sort();
    assert_eq!(s.deps_of(&run_id(&d)), want);
    assert_eq!(s.run_ids().len(), 4);
    let top = s.accepted("req-e", &["req-d", "req-a"]);
    assert_eq!(top["duplicate"], false, "{top}");
    assert!(s.deps_of(&run_id(&top)).contains(&a));
}

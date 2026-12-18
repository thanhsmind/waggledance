use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use waggledance_core::project_settings::ProjectPermissions;

#[allow(dead_code)]
#[path = "../src/paseo.rs"]
mod paseo;

enum Home<'a> {
    Set(&'a Path),
    Empty,
    Unset,
}

struct Sandbox {
    _dir: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    repo: PathBuf,
}

fn sandbox() -> Sandbox {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let data = dir.path().join("elsewhere").join("wd-data");
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    let out = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["init", "-q"])
        .output()
        .unwrap();
    assert!(out.status.success(), "git init: {out:?}");
    Sandbox {
        _dir: dir,
        home,
        data,
        repo,
    }
}

fn wd(home: &Path, wd_home: &Home, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_waggledance"));
    cmd.env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("WAGGLEDANCE_ROLE")
        .env_remove("WAGGLEDANCE_RUN_ID")
        .env_remove("PASEO_AGENT_ID")
        .env_remove("PASEO_HOME")
        .env_remove("BEEHIVE_CONFIG_DIR")
        .env_remove("XDG_CONFIG_HOME")
        .env("VISUAL", env!("CARGO_BIN_EXE_waggledance"))
        .stdin(Stdio::null());
    match wd_home {
        Home::Set(dir) => cmd.env("WAGGLEDANCE_HOME", dir),
        Home::Empty => cmd.env("WAGGLEDANCE_HOME", ""),
        Home::Unset => cmd.env_remove("WAGGLEDANCE_HOME"),
    };
    cmd.args(args).output().unwrap()
}

fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "exit {:?}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn register_and_list(s: &Sandbox, wd_home: &Home) -> Value {
    let reg: Value = serde_json::from_str(&ok(wd(
        &s.home,
        wd_home,
        &["register", s.repo.to_str().unwrap(), "--json"],
    )))
    .unwrap();
    let id = reg["project_id"].as_str().unwrap().to_string();
    let listed: Value = serde_json::from_str(&ok(wd(&s.home, wd_home, &["projects"]))).unwrap();
    let rows = listed["projects"].as_array().unwrap();
    assert!(
        rows.iter().any(|r| r["id"] == id.as_str()),
        "projects does not list {id}: {listed}"
    );
    listed
}

fn config_round_trip(s: &Sandbox, wd_home: &Home, dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("config.toml"), "[server]\nport = 7391\n").unwrap();
    ok(wd(&s.home, wd_home, &["config", "edit"]));
    let saved = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(saved.contains("port = 7391"), "marker lost: {saved}");
    assert!(saved.contains("[mcp]"), "config was not re-saved: {saved}");
}

#[test]
fn a_set_waggledance_home_holds_the_registry_and_config_and_leaves_home_alone() {
    let s = sandbox();
    let set = Home::Set(&s.data);
    register_and_list(&s, &set);
    assert!(s.data.join("registry.db").is_file());
    config_round_trip(&s, &set, &s.data);
    assert!(
        !s.home.join(".waggledance").exists(),
        "HOME gained .waggledance"
    );
    let under_home: Vec<_> = std::fs::read_dir(&s.home).unwrap().collect();
    assert!(under_home.is_empty(), "HOME was written: {under_home:?}");
}

#[test]
fn a_second_waggledance_home_sees_its_own_registry_only() {
    let s = sandbox();
    register_and_list(&s, &Home::Set(&s.data));
    let other = s.data.with_file_name("other-data");
    let listed: Value =
        serde_json::from_str(&ok(wd(&s.home, &Home::Set(&other), &["projects"]))).unwrap();
    assert_eq!(
        listed["projects"].as_array().map(Vec::len),
        Some(0),
        "{listed}"
    );
}

#[test]
fn a_set_waggledance_home_never_migrates_the_legacy_mdview_dir() {
    let s = sandbox();
    let legacy = s.home.join(".mdview");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("marker"), "legacy").unwrap();
    register_and_list(&s, &Home::Set(&s.data));
    assert_eq!(
        std::fs::read_to_string(legacy.join("marker")).unwrap(),
        "legacy"
    );
    assert!(!s.home.join(".waggledance").exists());
    assert!(!s.data.join("marker").exists());
}

#[cfg(unix)]
#[test]
fn an_empty_or_unset_waggledance_home_keeps_the_home_default() {
    for wd_home in [Home::Empty, Home::Unset] {
        let s = sandbox();
        register_and_list(&s, &wd_home);
        let default = s.home.join(".waggledance");
        assert!(default.join("registry.db").is_file());
        config_round_trip(&s, &wd_home, &default);
        assert!(!s.data.exists());
    }
}

#[cfg(unix)]
#[test]
fn an_unset_waggledance_home_still_migrates_the_legacy_mdview_dir() {
    let s = sandbox();
    let legacy = s.home.join(".mdview");
    std::fs::create_dir_all(&legacy).unwrap();
    std::fs::write(legacy.join("marker"), "legacy").unwrap();
    register_and_list(&s, &Home::Unset);
    assert!(!legacy.exists());
    assert_eq!(
        std::fs::read_to_string(s.home.join(".waggledance").join("marker")).unwrap(),
        "legacy"
    );
}

fn keys(env: &[String]) -> Vec<&str> {
    env.iter()
        .map(|e| e.split('=').next().unwrap_or(e))
        .collect()
}

#[test]
fn the_leader_env_never_carries_waggledance_home() {
    let open = ProjectPermissions::default();
    let listed = ProjectPermissions {
        allowed_modes: Vec::new(),
        env_allow: vec![
            "WAGGLEDANCE_HOME".into(),
            "WAGGLEDANCE_CORR".into(),
            "WAGGLEDANCE_RUN_ID".into(),
            "WAGGLEDANCE_ROLE".into(),
        ],
    };
    for request in [
        Some("WAGGLEDANCE_HOME=/evil:1"),
        Some("t-1:WAGGLEDANCE_HOME=/evil"),
        None,
    ] {
        let mut env = paseo::leader_env("WAGGLEDANCE_HOME=/evil", request);
        env.push("WAGGLEDANCE_HOME=/evil".into());
        for permissions in [&open, &listed] {
            let out = paseo::filter_env(env.clone(), permissions);
            assert!(
                !keys(&out).contains(&"WAGGLEDANCE_HOME"),
                "{request:?} leaked: {out:?}"
            );
            assert!(keys(&out).contains(&"WAGGLEDANCE_RUN_ID"), "{out:?}");
        }
    }
}

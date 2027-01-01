#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_waggledance");
const OLD_ORDER: &str = "RELEASE-ORDER: merge to main, then push the release tag";

const FAKE_PASEO: &str = r#"#!/usr/bin/env bash
D="@DIR@"
echo "$1" >> "$D/calls"
finish() {
  for _ in $(seq 600); do [ -e "$D/finish" ] && break; sleep 0.05; done
  echo "{\"agentId\":\"$1\",\"status\":\"completed\"}"
}
case "$1" in
  ls)
    want=""
    for a in "$@"; do case "$a" in waggledance.run=*) want="${a#waggledance.run=}";; esac; done
    sep=""; printf '['
    for f in "$D"/leaders/*; do
      [ -e "$f" ] || continue
      if [ -z "$want" ] || [ "$(cat "$f")" = "$want" ]; then
        printf '%s{"id":"%s","status":"running"}' "$sep" "$(basename "$f")"; sep=","
      fi
    done
    echo ']' ;;
  workspace) echo '[{"workspaceId":"wks-1","isolation":"local","cwd":"@ROOT@"}]' ;;
  provider) echo '[{"provider":"claude","status":"available","enabled":"Enabled"}]' ;;
  run)
    mode=""; run=""; last=""; prev=""
    for a in "$@"; do
      case "$a" in waggledance.run=*) run="${a#waggledance.run=}";; esac
      [ "$prev" = "--mode" ] && mode="$a"
      prev="$a"; last="$a"
    done
    n=$(( $(ls "$D/leaders" | wc -l) + 1 ))
    mkdir -p "$D/home/agents/x"
    echo "{\"runtimeInfo\":{\"modeId\":\"$mode\"}}" > "$D/home/agents/x/lead-$n.json"
    printf '%s' "$last" > "$D/prompts/$n"
    printf '%s' "$run" > "$D/leaders/lead-$n"
    finish "lead-$n" ;;
  send|wait) finish "$2" ;;
  inspect)
    status=running; [ -e "$D/finish" ] && status=idle
    archived=false; [ -e "$D/archived-$2" ] && archived=true
    echo "{\"Status\":\"$status\",\"Archived\":$archived,\"PendingPermissions\":[]}" ;;
esac
"#;

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Host {
    dir: tempfile::TempDir,
}

impl Host {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let host = Host { dir };
        for sub in ["home/.waggledance", "fake/leaders", "fake/prompts", "work"] {
            std::fs::create_dir_all(host.path(sub)).unwrap();
        }
        let script = FAKE_PASEO
            .replace("@DIR@", &host.path("fake").to_string_lossy())
            .replace("@ROOT@", &host.path("work").to_string_lossy());
        let paseo = host.path("fake/paseo");
        std::fs::write(&paseo, script).unwrap();
        std::fs::set_permissions(&paseo, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            host.path("home/.waggledance/config.toml"),
            format!(
                "[paseo]\nenabled = true\nbinary = {:?}\n[upkeep]\ninterval_minutes = 0\n\
                 [worktree_sweep]\nenabled = false\n",
                paseo.to_string_lossy()
            ),
        )
        .unwrap();
        host
    }

    fn path(&self, sub: &str) -> PathBuf {
        self.dir.path().join(sub)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.args(args)
            .current_dir(self.path("work"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.path("home"))
            .env("WAGGLEDANCE_HOME", self.path("home/.waggledance"))
            .env("PASEO_HOME", self.path("fake/home"))
            .stdin(Stdio::null());
        cmd
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = self.command(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null)
    }

    fn serve(&self) -> Daemon {
        Daemon(
            self.command(&["serve"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn run(&self, id: &str) -> Value {
        self.json(&["runs", "show", id])["runs"][0].clone()
    }

    fn count(&self, sub: &str) -> usize {
        std::fs::read_dir(self.path(sub)).unwrap().count()
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("fake/calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(25);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn touch(path: &Path) {
    std::fs::write(path, "").unwrap();
}

#[test]
fn a_killed_daemon_never_repeats_an_order_and_a_follow_up_carries_only_itself() {
    let host = Host::new();
    host.json(&["register", ".", "--name", "demo"]);
    let project = host.json(&["projects"])["projects"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let first = host.json(&[
        "dispatch",
        "--project",
        &project,
        "--leader",
        "--task",
        OLD_ORDER,
    ]);
    let first = first["run_id"].as_str().unwrap().to_string();

    let daemon = host.serve();
    until("the leader on the run row", || {
        host.run(&first)["pane_id"] == "paseo:lead-1"
    });
    assert_eq!(host.run(&first)["status"], "working");
    drop(daemon);

    let daemon = host.serve();
    until("the restarted daemon to watch the leader", || {
        host.calls().iter().any(|c| c == "wait")
    });
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(host.count("fake/prompts"), 1, "the order went out once");
    assert!(!host.calls().iter().any(|c| c == "send"));
    touch(&host.path("fake/finish"));
    until("the first run to end", || {
        host.run(&first)["status"] == "done"
    });

    touch(&host.path("fake/archived-lead-1"));
    let ask = "Which SHA is main at? Read only.";
    let second = host.json(&[
        "dispatch",
        "--project",
        &project,
        "--leader",
        "--follow-up-of",
        &first,
        "--task",
        ask,
    ]);
    let second = second["run_id"].as_str().unwrap().to_string();
    until("the follow-up to end", || {
        host.run(&second)["status"] == "done"
    });
    let prompt = std::fs::read_to_string(host.path("fake/prompts/2")).unwrap();
    assert!(prompt.starts_with(ask), "{prompt}");
    assert!(!prompt.contains("RELEASE-ORDER"), "{prompt}");
    assert!(
        prompt.contains(&second) && prompt.contains(&first),
        "{prompt}"
    );
    assert_eq!(host.run(&second)["continuation"], "recover");
    drop(daemon);

    let (calls, leaders) = (host.calls().len(), host.count("fake/leaders"));
    let facts = host.json(&["facts", &project]);
    assert_eq!(facts["runs"]["latest"][0]["run_id"], second.as_str());
    assert!(!facts["unverified"].as_array().unwrap().is_empty());
    assert_eq!(host.calls().len(), calls, "facts never asks Paseo");
    assert_eq!(host.count("fake/leaders"), leaders);
    assert_eq!(host.json(&["runs", "--full"])["total"], 2);
}

#[test]
fn an_upgrade_from_a_store_without_delivery_phase_watches_the_running_leader() {
    let host = Host::new();
    host.json(&["register", ".", "--name", "demo"]);
    let project = host.json(&["projects"])["projects"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let sent = host.json(&[
        "dispatch",
        "--project",
        &project,
        "--leader",
        "--task",
        OLD_ORDER,
    ]);
    let sent = sent["run_id"].as_str().unwrap().to_string();
    let daemon = host.serve();
    until("the leader on the run row", || {
        host.run(&sent)["pane_id"] == "paseo:lead-1"
    });
    drop(daemon);

    let db = rusqlite::Connection::open(host.path("home/.waggledance/registry.db")).unwrap();
    db.execute_batch(
        "UPDATE runs SET pane_id='paseo:pending';
         ALTER TABLE runs DROP COLUMN delivery_phase;
         PRAGMA user_version=30;",
    )
    .unwrap();
    drop(db);

    let _daemon = host.serve();
    until("the upgraded daemon to find the leader", || {
        host.run(&sent)["pane_id"] == "paseo:lead-1"
    });
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(host.count("fake/prompts"), 1, "the order went out once");
    assert!(!host.calls().iter().any(|c| c == "send"));
    touch(&host.path("fake/finish"));
    until("the run to end", || host.run(&sent)["status"] == "done");
}

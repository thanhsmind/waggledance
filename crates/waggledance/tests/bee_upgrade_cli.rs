#![cfg(unix)]

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

const FAKE_BEE: &str = r#"#!/bin/sh
echo "${SKILLSTATION_WORKSPACE-unset}" >> workspace.log
root="$3"
mode=plan
if [ "$5" = "--apply" ]; then
  mode=apply
  if [ -f apply.sh ]; then . ./apply.sh; fi
fi
sed "s|@ROOT@|$root|g" "$mode.json"
if [ "$mode" = apply ] && [ -f exit_code ]; then exit "$(cat exit_code)"; fi
exit 0
"#;

const STAMPS: [&str; 6] = [
    ".agents/skills/.bee-render.json",
    ".agents/skills/.bee-skills-version.json",
    ".claude/skills/.bee-render.json",
    ".claude/skills/.bee-skills-version.json",
    ".opencode/skills/.bee-render.json",
    ".opencode/skills/.bee-skills-version.json",
];

const WRITE_VERSION: &str = r#"echo '{"bee_version":"9.9.9"}' > "$root/.bee/onboarding.json""#;

struct Fixture {
    dir: TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fx = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        let source = fx.source();
        write(&source.join("packages/bee/AGENTS.block.md"), "block");
        let bin = source.join(".bee/bin/bee");
        write(&bin, FAKE_BEE);
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();

        let app = fx.app();
        write(
            &app.join(".bee/onboarding.json"),
            r#"{"bee_version":"1.0.0"}"#,
        );
        write(&app.join("AGENTS.md"), "old\n");
        write(&app.join("README.md"), "readme\n");
        fx.git(&["init", "-q", "-b", "main"]);
        let hooks = app.join(".git/hooks");
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", hooks.to_str().unwrap()),
        ] {
            fx.git(&["config", key, value]);
        }
        fx.git(&["add", "."]);
        fx.git(&["commit", "-q", "-m", "init"]);
        for (root, name) in [(&source, "src"), (&app, "app")] {
            let out = fx
                .cmd()
                .args(["register", root.to_str().unwrap(), "--name", name])
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", text(&out.stderr));
        }
        fx.plan(json!([
            { "action": "update_agents_block", "path": "AGENTS.md" },
            { "action": "write_onboarding", "path": ".bee/onboarding.json" }
        ]));
        fx
    }

    fn source(&self) -> PathBuf {
        self.dir.path().join("src")
    }

    fn app(&self) -> PathBuf {
        self.dir.path().join("app")
    }

    fn cmd(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_waggledance"));
        cmd.env("HOME", self.dir.path())
            .env("WAGGLEDANCE_HOME", self.dir.path().join(".waggledance"))
            .env_remove("SKILLSTATION_WORKSPACE")
            .env_remove("XDG_CONFIG_HOME")
            .stdin(Stdio::null());
        cmd
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(self.app())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    }

    fn plan(&self, items: Value) {
        self.payload(
            "plan.json",
            json!({ "status": "changes_needed", "plan": items }),
        );
    }

    fn applied(&self, items: Value) {
        self.payload(
            "apply.json",
            json!({ "status": "applied", "recheck": "up_to_date", "applied": items }),
        );
    }

    fn payload(&self, file: &str, mut body: Value) {
        body["bee_version"] = json!("9.9.9");
        if body.get("skills").is_none() {
            body["skills"] = json!({ "targets": [], "skipped": [] });
        }
        write(&self.source().join(file), &body.to_string());
    }

    fn on_apply(&self, script: &str) {
        write(&self.source().join("apply.sh"), script);
    }

    fn upgrade(&self, args: &[&str]) -> Output {
        let mut cmd = self.cmd();
        cmd.args(["bee", "upgrade", "--project", "app"]).args(args);
        cmd.output().unwrap()
    }

    fn head_files(&self) -> Vec<String> {
        self.git(&["show", "--name-only", "--format=", "HEAD"])
            .lines()
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    fn seen_workspaces(&self) -> Vec<String> {
        fs::read_to_string(self.source().join("workspace.log"))
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }
}

fn write(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::File::create(path)
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn report(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {} / {}", text(&out.stdout), text(&out.stderr)))
}

fn write_failed(fx: &Fixture) {
    fx.on_apply(r#"echo new > "$root/AGENTS.md""#);
    fx.payload(
        "apply.json",
        json!({
            "status": "write_failed",
            "reason": "1 write(s) failed, the first at .bee/LEADER.md - Read-only file system (os error 30). FIX: make the project writable and run the same command again.",
            "recheck": "changes_needed",
            "applied": [{ "action": "update_agents_block", "path": "AGENTS.md" }],
            "failed": [
                { "action": "copy_leader", "path": ".bee/LEADER.md", "error": "Read-only file system (os error 30)" },
                { "action": "write_skill_stamp", "path": ".claude/skills/.bee-render.json", "error": "Permission denied (os error 13)" }
            ]
        }),
    );
    write(&fx.source().join("exit_code"), "1");
}

#[test]
fn a_write_failed_project_exits_non_zero_and_names_every_file_and_reason() {
    let fx = Fixture::new();
    write_failed(&fx);
    let head = fx.git(&["rev-parse", "HEAD"]);

    let out = fx.upgrade(&["--apply"]);

    let shown = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{shown}");
    assert!(shown.contains("failed: 1"), "{shown}");
    for want in [
        "write_failed",
        ".bee/LEADER.md",
        "Read-only file system",
        ".claude/skills/.bee-render.json",
        "Permission denied",
    ] {
        assert!(shown.contains(want), "{want}: {shown}");
    }
    assert!(text(&out.stderr).contains("app"), "{}", text(&out.stderr));
    assert_eq!(fx.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn a_write_failed_json_report_lists_the_writes_and_the_files_left_uncommitted() {
    let fx = Fixture::new();
    write_failed(&fx);

    let out = fx.upgrade(&["--apply", "--json"]);

    assert_eq!(out.status.code(), Some(1));
    let outcome = report(&out)["projects"][0]["outcome"].clone();
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert_eq!(
        outcome["writes"],
        json!([
            { "path": ".bee/LEADER.md", "error": "Read-only file system (os error 30)" },
            { "path": ".claude/skills/.bee-render.json", "error": "Permission denied (os error 13)" }
        ])
    );
    assert_eq!(outcome["files"], json!(["AGENTS.md"]));
}

#[test]
fn a_non_zero_exit_with_an_applied_status_is_still_a_failure() {
    let fx = Fixture::new();
    fx.applied(json!([]));
    write(&fx.source().join("exit_code"), "3");

    let out = fx.upgrade(&["--apply", "--json"]);

    assert_eq!(out.status.code(), Some(1));
    let outcome = report(&out)["projects"][0]["outcome"].clone();
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert!(
        outcome["error"].as_str().unwrap().contains("exited 3"),
        "{outcome}"
    );
}

#[test]
fn an_apply_that_left_the_old_version_behind_is_a_failure_not_up_to_date() {
    let fx = Fixture::new();
    fx.applied(json!([{ "action": "write_onboarding", "path": ".bee/onboarding.json" }]));

    let out = fx.upgrade(&["--apply", "--json"]);

    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stdout));
    let outcome = report(&out)["projects"][0]["outcome"].clone();
    assert_eq!(outcome["status"], "failed", "{outcome}");
    let error = outcome["error"].as_str().unwrap();
    assert!(
        error.contains("1.0.0") && error.contains("9.9.9"),
        "{error}"
    );
}

#[test]
fn a_failed_commit_exits_non_zero() {
    let fx = Fixture::new();
    fx.on_apply(WRITE_VERSION);
    fx.applied(json!([{ "action": "write_onboarding", "path": ".bee/onboarding.json" }]));
    let hook = fx.app().join(".git/hooks/pre-commit");
    write(&hook, "#!/bin/sh\necho refused >&2\nexit 1\n");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();

    let out = fx.upgrade(&["--apply"]);

    assert!(text(&out.stdout).contains("applied_not_committed"));
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn the_configured_skillstation_workspace_reaches_every_bee_call() {
    let fx = Fixture::new();
    let hub = fx.dir.path().join("hub");
    fs::create_dir_all(&hub).unwrap();
    write(
        &fx.dir.path().join(".waggledance/config.toml"),
        &format!("[skillstation]\nworkspace = \"{}\"\n", hub.display()),
    );
    fx.on_apply(WRITE_VERSION);
    fx.applied(json!([{ "action": "write_onboarding", "path": ".bee/onboarding.json" }]));

    let out = fx.upgrade(&["--apply", "--json"]);

    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let hub = hub.display().to_string();
    assert_eq!(fx.seen_workspaces(), [hub.clone(), hub.clone()]);
    assert_eq!(
        report(&out)["skillstation_workspace"],
        json!({ "path": hub, "source": "config" })
    );
}

#[test]
fn the_environment_wins_over_the_configured_skillstation_workspace() {
    let fx = Fixture::new();
    let hub = fx.dir.path().join("env-hub");
    fs::create_dir_all(&hub).unwrap();
    write(
        &fx.dir.path().join(".waggledance/config.toml"),
        "[skillstation]\nworkspace = \"/from/config\"\n",
    );

    let out = fx
        .cmd()
        .args(["bee", "upgrade", "--project", "app", "--json"])
        .env("SKILLSTATION_WORKSPACE", &hub)
        .output()
        .unwrap();

    let hub = hub.display().to_string();
    assert_eq!(fx.seen_workspaces(), std::slice::from_ref(&hub));
    assert_eq!(
        report(&out)["skillstation_workspace"],
        json!({ "path": hub, "source": "environment" })
    );
}

#[test]
fn an_unknown_skillstation_workspace_is_said_in_text_and_json() {
    let fx = Fixture::new();

    let shown = text(&fx.upgrade(&[]).stdout);
    assert!(
        shown.contains("SKILLSTATION_WORKSPACE is not set"),
        "{shown}"
    );
    assert!(shown.contains("[skillstation] workspace"), "{shown}");

    let json = report(&fx.upgrade(&["--json"]));
    assert_eq!(json["skillstation_workspace"], Value::Null);
    assert!(json["warnings"][0]
        .as_str()
        .unwrap()
        .contains("SKILLSTATION_WORKSPACE is not set"));
}

#[test]
fn every_skill_marker_is_committed_even_when_an_older_upgrade_left_it_untracked() {
    let fx = Fixture::new();
    write(&fx.app().join(STAMPS[2]), "left behind\n");
    write(&fx.app().join("notes.txt"), "mine\n");
    write(&fx.app().join("README.md"), "my edit\n");
    let items: Vec<Value> = STAMPS
        .iter()
        .map(|p| json!({ "action": "write_skill_stamp", "path": p }))
        .chain([json!({ "action": "write_onboarding", "path": ".bee/onboarding.json" })])
        .collect();
    fx.plan(json!(items));
    fx.applied(json!(items));
    fx.on_apply(&format!(
        "{WRITE_VERSION}\nfor f in {}; do mkdir -p \"$(dirname \"$root/$f\")\"; echo new > \"$root/$f\"; done\n",
        STAMPS.join(" ")
    ));

    let out = fx.upgrade(&["--apply", "--json"]);

    let outcome = report(&out)["projects"][0]["outcome"].clone();
    assert_eq!(outcome["status"], "upgraded", "{outcome}");
    let mut want = vec![STAMPS[0], STAMPS[1], ".bee/onboarding.json"];
    want.extend(&STAMPS[2..]);
    assert_eq!(fx.head_files(), want);
    assert_eq!(
        fx.git(&["status", "--porcelain"]),
        " M README.md\n?? notes.txt\n"
    );
}

#[test]
fn a_current_marker_an_older_upgrade_left_untracked_joins_the_commit_but_a_deleted_one_does_not() {
    let fx = Fixture::new();
    write(&fx.app().join(STAMPS[5]), "tracked\n");
    fx.git(&["add", STAMPS[5]]);
    fx.git(&["commit", "-q", "-m", "marker"]);
    fs::remove_file(fx.app().join(STAMPS[5])).unwrap();
    write(&fx.app().join(STAMPS[2]), "already current\n");
    write(
        &fx.app().join(".claude/skills/mine/.bee-render.json"),
        "mine\n",
    );
    fx.on_apply(WRITE_VERSION);
    fx.applied(json!([{ "action": "write_onboarding", "path": ".bee/onboarding.json" }]));

    fx.upgrade(&["--apply"]);

    assert_eq!(fx.head_files(), [".bee/onboarding.json", STAMPS[2]]);
    assert_eq!(
        fx.git(&["status", "--porcelain", "-uall"]),
        format!(
            " D {}\n?? .claude/skills/mine/.bee-render.json\n",
            STAMPS[5]
        )
    );
}

#[test]
fn a_file_bee_reports_written_beyond_its_plan_is_committed_and_a_stray_one_is_not() {
    let fx = Fixture::new();
    fx.plan(json!([{ "action": "update_agents_block", "path": "AGENTS.md" }]));
    fx.applied(json!([
        { "action": "update_agents_block", "path": "AGENTS.md" },
        { "action": "write_onboarding", "path": ".bee/onboarding.json" },
        { "action": "write_skill_stamp", "path": STAMPS[2] }
    ]));
    fx.on_apply(&format!(
        "{WRITE_VERSION}\nmkdir -p \"$root/.claude/skills\"\necho new > \"$root/{}\"\necho new > \"$root/AGENTS.md\"\necho stray > \"$root/stray.txt\"\n",
        STAMPS[2]
    ));

    fx.upgrade(&["--apply"]);

    assert_eq!(
        fx.head_files(),
        [".bee/onboarding.json", STAMPS[2], "AGENTS.md"]
    );
    assert_eq!(fx.git(&["status", "--porcelain"]), "?? stray.txt\n");
}

#[test]
fn a_users_edit_in_a_file_bee_wrote_beyond_its_plan_is_reported_not_committed() {
    let fx = Fixture::new();
    write(&fx.app().join("README.md"), "my edit\n");
    fx.applied(json!([
        { "action": "write_onboarding", "path": ".bee/onboarding.json" },
        { "action": "surprise", "path": "README.md" }
    ]));
    fx.on_apply(WRITE_VERSION);

    let out = fx.upgrade(&["--apply", "--json"]);

    assert_eq!(fx.head_files(), [".bee/onboarding.json"]);
    let notices = report(&out)["projects"][0]["notices"].to_string();
    assert!(notices.contains("README.md"), "{notices}");
}

#[test]
fn a_dry_run_lists_the_skills_bee_leaves_alone_with_its_reason() {
    let fx = Fixture::new();
    let reason =
        "it differs from bee 1.0.0 while the version marker is missing - it stays untouched";
    let kept = json!([
        { "skill": "bee-notes", "target": "repo-claude", "reason": reason },
        { "target": "skillstation-principles", "reason": "the hub cannot be read" }
    ]);
    fx.payload(
        "plan.json",
        json!({
            "status": "up_to_date",
            "plan": [],
            "skills": { "targets": [], "skipped": kept }
        }),
    );

    let shown = text(&fx.upgrade(&[]).stdout);
    for want in ["bee-notes", "repo-claude", reason, "the hub cannot be read"] {
        assert!(shown.contains(want), "{want}: {shown}");
    }
    let json = report(&fx.upgrade(&["--json"]));
    assert_eq!(
        json["projects"][0]["skipped_skills"],
        json!([
            { "skill": "bee-notes", "target": "repo-claude", "reason": reason },
            { "skill": null, "target": "skillstation-principles", "reason": "the hub cannot be read" }
        ])
    );
}

#[test]
fn the_mcp_tool_marks_a_write_failed_run_as_an_error_and_names_the_files() {
    let fx = Fixture::new();
    write_failed(&fx);
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "waggledance_bee_upgrade",
            "arguments": { "apply": true, "projects": ["app"] }
        }
    });
    let mut child = fx
        .cmd()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let out = child.wait_with_output().unwrap();

    let result = report(&out)["result"].clone();
    assert_eq!(result["isError"], true, "{result}");
    let shown = result["content"][0]["text"].as_str().unwrap();
    for want in [
        ".bee/LEADER.md",
        "Read-only file system",
        "SKILLSTATION_WORKSPACE is not set",
    ] {
        assert!(shown.contains(want), "{want}: {shown}");
    }
    assert_eq!(
        result["structuredContent"]["projects"][0]["outcome"]["status"],
        "failed"
    );
}

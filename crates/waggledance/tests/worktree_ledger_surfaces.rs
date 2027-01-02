use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use tempfile::TempDir;

struct Fleet {
    home: TempDir,
    mixed: String,
    residue: String,
    plain: String,
}

fn plain_canonical(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap();
    match canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) if cfg!(windows) => PathBuf::from(plain),
        _ => canonical,
    }
}

fn git_ok(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

fn repo(base: &Path, name: &str) -> PathBuf {
    let root = base.join(name).join("main");
    std::fs::create_dir_all(&root).unwrap();
    git_ok(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("f.txt"), "base\n").unwrap();
    git_ok(&root, &["add", "f.txt"]);
    git_ok(&root, &["commit", "-q", "-m", "base"]);
    root
}

fn add_worktree(root: &Path, feature: &str) -> PathBuf {
    let wt = root.parent().unwrap().join(feature);
    let branch = format!("wt/{feature}");
    git_ok(
        root,
        &["worktree", "add", "-q", "-b", &branch, wt.to_str().unwrap()],
    );
    wt
}

fn cmd(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_waggledance"));
    cmd.env("HOME", home)
        .env("WAGGLEDANCE_HOME", home.join(".waggledance"))
        .env_remove("WAGGLEDANCE_ROLE")
        .env_remove("WAGGLEDANCE_RUN_ID")
        .env_remove("PASEO_AGENT_ID")
        .env_remove("PASEO_HOME")
        .env_remove("BEEHIVE_CONFIG_DIR")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(Stdio::null());
    cmd
}

fn ok(out: Output) -> Value {
    assert!(
        out.status.success(),
        "exit {:?}\nstdout: {}\nstderr: {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn run(home: &Path, args: &[&str]) -> Value {
    ok(cmd(home).args(args).output().unwrap())
}

fn register(home: &Path, root: &Path) -> String {
    let v = run(home, &["register", root.to_str().unwrap(), "--json"]);
    v["project_id"].as_str().unwrap().to_string()
}

fn fleet() -> Fleet {
    let home = tempfile::tempdir().unwrap();
    let base = plain_canonical(home.path());
    std::fs::create_dir_all(base.join(".waggledance")).unwrap();
    std::fs::write(
        base.join(".waggledance/config.toml"),
        "[paseo]\nenabled = false\n",
    )
    .unwrap();

    let mixed_root = repo(&base, "mixed");
    let ahead = add_worktree(&mixed_root, "ahead");
    std::fs::write(ahead.join("f.txt"), "ahead\n").unwrap();
    git_ok(&ahead, &["commit", "-q", "-am", "unmerged work"]);
    let dirty = add_worktree(&mixed_root, "dirty");
    std::fs::write(dirty.join("f.txt"), "edited\n").unwrap();
    add_worktree(&mixed_root, "done");

    let residue_root = repo(&base, "residue");
    add_worktree(&residue_root, "done");

    let plain_root = base.join("plain");
    std::fs::create_dir_all(&plain_root).unwrap();

    let mixed = register(&base, &mixed_root);
    let residue = register(&base, &residue_root);
    let plain = register(&base, &plain_root);
    Fleet {
        home,
        mixed,
        residue,
        plain,
    }
}

fn verdicts(rows: &Value) -> Vec<(String, String, u64)> {
    let mut out: Vec<_> = rows
        .as_array()
        .unwrap_or_else(|| panic!("worktrees is not a list: {rows}"))
        .iter()
        .map(|r| {
            (
                r["branch"].as_str().unwrap().to_string(),
                r["verdict"].as_str().unwrap().to_string(),
                r["ahead"].as_u64().unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

fn rollup_row<'a>(rollup: &'a Value, id: &str) -> &'a Value {
    rollup["projects"]
        .as_array()
        .unwrap_or_else(|| panic!("no projects list: {rollup}"))
        .iter()
        .find(|p| p["project_id"] == id)
        .unwrap_or_else(|| panic!("no rollup row for {id}: {rollup}"))
}

#[test]
fn one_project_ask_state_carries_a_worktree_row_per_linked_worktree() {
    let f = fleet();
    let answer = run(f.home.path(), &["state", &f.mixed, "--full"]);
    let one = &answer["project"];
    assert_eq!(one["project_id"], f.mixed.as_str(), "{answer}");
    assert_eq!(
        verdicts(&one["worktrees"]),
        vec![
            ("wt/ahead".into(), "unpromoted".into(), 1),
            ("wt/dirty".into(), "orphaned".into(), 0),
            ("wt/done".into(), "promoted".into(), 0),
        ],
        "{one}"
    );
    let rows = one["worktrees"].as_array().unwrap();
    for row in rows {
        for key in [
            "path",
            "branch",
            "feature",
            "ahead",
            "dirty",
            "last_commit_at",
            "verdict",
            "runs",
            "reason",
        ] {
            assert!(row.get(key).is_some(), "row lacks {key}: {row}");
        }
        assert!(!row["reason"].as_str().unwrap().is_empty());
    }
    assert!(one.get("worktrees_error").is_none(), "{one}");

    let answer = run(f.home.path(), &["state", &f.plain, "--full"]);
    let plain = &answer["project"];
    assert!(plain.get("worktrees").is_none(), "{answer}");
    assert!(plain["worktrees_error"].as_str().is_some(), "{plain}");
}

#[test]
fn the_rollup_counts_unfinished_worktrees_and_promoted_residue_only_as_prunable() {
    let f = fleet();
    let rollup = run(f.home.path(), &["state", "--full"]);

    let mixed = &rollup_row(&rollup, &f.mixed)["worktrees"];
    assert_eq!(mixed["unpromoted"], 1, "{mixed}");
    assert_eq!(mixed["orphaned"], 1, "{mixed}");
    assert_eq!(mixed["in_flight"], 0, "{mixed}");
    assert_eq!(mixed["prunable"], 1, "{mixed}");

    let residue = &rollup_row(&rollup, &f.residue)["worktrees"];
    assert_eq!(residue["prunable"], 1, "{residue}");
    for key in ["unpromoted", "orphaned", "in_flight"] {
        assert!(
            residue.get(key).is_none_or(|v| v == 0),
            "promoted-only project counted {key}: {residue}"
        );
    }

    let plain = rollup_row(&rollup, &f.plain);
    assert!(plain.get("worktrees").is_none(), "{plain}");
    assert!(plain["worktrees_error"].as_str().is_some(), "{plain}");

    let summary = run(f.home.path(), &["state"]);
    let row = rollup_row(&summary, &f.mixed);
    assert_eq!(row["worktrees"], *mixed, "{summary}");
}

#[test]
fn the_supervisor_board_lists_unpromoted_and_orphaned_worktrees_with_a_dispatch_answer() {
    let f = fleet();
    let cwd = f.home.path().display().to_string();
    let board = run(f.home.path(), &["board", "--json", "--cwd", &cwd]);
    assert_eq!(board["role"], "supervisor", "{board}");
    assert!(board.get("unpromoted_truncated").is_none(), "{board}");
    let list = board["unpromoted"]
        .as_array()
        .unwrap_or_else(|| panic!("no unpromoted list: {board}"));
    let mut seen: Vec<(String, String, String)> = list
        .iter()
        .map(|u| {
            (
                u["project_id"].as_str().unwrap().to_string(),
                u["branch"].as_str().unwrap().to_string(),
                u["verdict"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    seen.sort();
    assert_eq!(
        seen,
        vec![
            (f.mixed.clone(), "wt/ahead".into(), "unpromoted".into()),
            (f.mixed.clone(), "wt/dirty".into(), "orphaned".into()),
        ],
        "{board}"
    );
    for u in list {
        let branch = u["branch"].as_str().unwrap();
        let reason = u["reason"].as_str().unwrap();
        assert_eq!(
            u["answer"],
            format!(
                "waggledance dispatch --project {} --leader --task \"merge or drop {branch}: {reason}\"",
                f.mixed
            ),
            "{u}"
        );
    }
}

#[test]
fn a_leader_board_carries_no_worktree_list() {
    let f = fleet();
    let cwd = f.home.path().display().to_string();
    let board = ok(cmd(f.home.path())
        .env("WAGGLEDANCE_ROLE", "leader")
        .args(["board", "--json", "--cwd", &cwd])
        .output()
        .unwrap());
    assert_eq!(board["role"], "leader", "{board}");
    assert!(board.get("unpromoted").is_none(), "{board}");
}

#[test]
fn a_live_hold_moves_a_branch_from_merge_or_drop_to_leave_alone() {
    let f = fleet();
    let root = plain_canonical(f.home.path()).join("mixed/main");
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let hold = serde_json::json!({ "holds": [{ "holder": "dirty", "feature": "dirty", "cell": "c-1",
        "session": "s", "ttl_seconds": 3600, "mirrored_at": now, "released_at": null }] });
    let runtime = root.join(".bee/runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::write(runtime.join("cross-worktree-holds.json"), hold.to_string()).unwrap();
    let cwd = f.home.path().display().to_string();
    let board = run(f.home.path(), &["board", "--json", "--cwd", &cwd]);
    let listed = board["unpromoted"].as_array().unwrap();
    assert!(listed.iter().all(|u| u["branch"] != "wt/dirty"), "{board}");
    assert_eq!(board["kept"][0]["branches"][0], "wt/dirty", "{board}");
    assert_eq!(board["kept"][0]["verdict"], "in_flight", "{board}");
    assert!(board["kept"][0].get("answer").is_none(), "{board}");

    let state = run(f.home.path(), &["state", &f.mixed]);
    let project = state.get("project").unwrap_or(&state);
    assert_eq!(project["feature"], "dirty", "{state}");
    assert_eq!(project["lanes"][0]["activity"], "working", "{state}");
}

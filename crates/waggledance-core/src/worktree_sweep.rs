use crate::process::{run_with_deadline, RunError, RunOutput};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use time::OffsetDateTime;

const GIT_TIMEOUT: Duration = Duration::from_secs(30);
const GIT_CAP: usize = 8 * 1024 * 1024;
const REASON_CHARS: usize = 200;
const UPKEEP_PREFIXES: [&str; 5] = [
    ".bee/",
    "docs/knowledge/",
    ".claude/skills/",
    ".agents/skills/",
    ".opencode/skills/",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    Selected {
        linked_worktrees: usize,
        paths: Vec<String>,
    },
    Inactive,
    NoWorktrees,
    NotGit,
    Error(String),
}

pub fn is_upkeep_path(path: &str) -> bool {
    UPKEEP_PREFIXES
        .iter()
        .any(|p| path.starts_with(p) || (path.ends_with('/') && p.starts_with(path)))
}

pub fn git(root: &Path, args: &[&str]) -> Result<RunOutput, String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(["-c", "core.quotepath=off"])
        .args(args)
        .current_dir(root)
        .env("GIT_OPTIONAL_LOCKS", "0");
    match run_with_deadline(&mut cmd, None, GIT_TIMEOUT, GIT_CAP) {
        Ok(out) if out.truncated => Err("git output was too large".into()),
        Ok(out) => Ok(out),
        Err(RunError::Spawn(e)) => Err(format!("could not run git: {e}")),
        Err(RunError::Timeout(secs)) => Err(format!("git timed out after {secs} s")),
    }
}

pub fn git_failure(out: &RunOutput) -> String {
    out.stderr
        .trim()
        .chars()
        .take(REASON_CHARS)
        .collect::<String>()
}

pub fn status_entries(stdout: &[u8]) -> Vec<(String, bool)> {
    let text = String::from_utf8_lossy(stdout);
    let mut entries = text.split('\0').filter(|e| !e.is_empty());
    let mut found = Vec::new();
    while let Some(entry) = entries.next() {
        let (Some(xy), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        if xy.contains('R') || xy.contains('C') {
            entries.next();
        }
        found.push((path.to_string(), xy.contains('D')));
    }
    found
}

pub fn touched_since(path: &Path, since: SystemTime) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t >= since)
}

pub fn touched_paths(tree: &Path, since: SystemTime) -> Result<Vec<String>, String> {
    let status = git(
        tree,
        &["status", "--porcelain", "-z", "--untracked-files=normal"],
    )?;
    if !status.ok {
        return Err(git_failure(&status));
    }
    let mut touched = Vec::new();
    for (path, deleted) in status_entries(&status.stdout) {
        if is_upkeep_path(&path) {
            continue;
        }
        let full = tree.join(&path);
        let probe = if deleted {
            full.parent().unwrap_or(tree).to_path_buf()
        } else {
            full
        };
        if touched_since(&probe, since) {
            touched.push(path);
        }
    }
    Ok(touched)
}

fn linked_worktrees(root: &Path) -> Result<Vec<PathBuf>, String> {
    let list = git(root, &["worktree", "list", "--porcelain"])?;
    if !list.ok {
        return Err(git_failure(&list));
    }
    Ok(String::from_utf8_lossy(&list.stdout)
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .skip(1)
        .map(PathBuf::from)
        .collect())
}

fn committed_paths(root: &Path, since: OffsetDateTime) -> Result<Vec<String>, String> {
    let since_arg = format!("--since=@{}", since.unix_timestamp());
    let log = git(
        root,
        &[
            "log",
            "--all",
            "--no-merges",
            &since_arg,
            "--format=",
            "--name-only",
        ],
    )?;
    if log.ok {
        return Ok(String::from_utf8_lossy(&log.stdout)
            .lines()
            .filter(|l| !l.is_empty() && !is_upkeep_path(l))
            .map(str::to_string)
            .collect());
    }
    if git_failure(&log).contains("does not have any commits") {
        return Ok(Vec::new());
    }
    Err(git_failure(&log))
}

fn select(root: &Path, since: OffsetDateTime) -> Result<Activity, String> {
    let top = git(
        root,
        &["rev-parse", "--is-inside-work-tree", "--show-toplevel"],
    )?;
    if !top.ok {
        let why = git_failure(&top);
        return if why.contains("not a git repository") {
            Ok(Activity::NotGit)
        } else {
            Err(why)
        };
    }
    let top_text = String::from_utf8_lossy(&top.stdout).into_owned();
    let mut lines = top_text.lines();
    let (Some("true"), Some(toplevel)) = (lines.next(), lines.next()) else {
        return Ok(Activity::NotGit);
    };
    let main = Path::new(toplevel);
    if !main.join(".git").is_dir() {
        return Ok(Activity::NotGit);
    }
    let linked = linked_worktrees(root)?;
    if linked.is_empty() {
        return Ok(Activity::NoWorktrees);
    }
    let mut paths: BTreeSet<String> = committed_paths(root, since)?.into_iter().collect();
    let since_time = SystemTime::from(since);
    paths.extend(touched_paths(main, since_time)?);
    for tree in &linked {
        if !tree.is_dir() {
            continue;
        }
        let name = tree
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        paths.extend(
            touched_paths(tree, since_time)?
                .into_iter()
                .map(|p| format!("{name}/{p}")),
        );
    }
    if paths.is_empty() {
        return Ok(Activity::Inactive);
    }
    Ok(Activity::Selected {
        linked_worktrees: linked.len(),
        paths: paths.into_iter().collect(),
    })
}

pub fn activity(root: &Path, since: OffsetDateTime) -> Activity {
    select(root, since).unwrap_or_else(Activity::Error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let main = base.path().join("main");
        std::fs::create_dir_all(&main).unwrap();
        run(&main, &["init", "-q"]);
        std::fs::write(main.join("seed.txt"), "seed").unwrap();
        run(&main, &["add", "."]);
        let old = "2020-01-01T00:00:00Z";
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", "seed"])
            .env("GIT_AUTHOR_DATE", old)
            .env("GIT_COMMITTER_DATE", old)
            .current_dir(&main)
            .output()
            .unwrap();
        assert!(out.status.success());
        (base, main)
    }

    fn linked(base: &Path, main: &Path) -> PathBuf {
        let tree = base.join("wt-feat");
        run(
            main,
            &[
                "worktree",
                "add",
                "-q",
                tree.to_str().unwrap(),
                "-b",
                "feat",
            ],
        );
        tree
    }

    fn commit_in(tree: &Path, file: &str) {
        let full = tree.join(file);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, "x").unwrap();
        run(tree, &["add", "."]);
        run(tree, &["commit", "-q", "-m", "change"]);
    }

    fn hour_ago() -> OffsetDateTime {
        OffsetDateTime::now_utc() - time::Duration::hours(1)
    }

    #[test]
    fn a_commit_on_a_non_current_branch_selects_the_project() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        commit_in(&tree, "src/lib.rs");
        assert_eq!(
            activity(&main, hour_ago()),
            Activity::Selected {
                linked_worktrees: 1,
                paths: vec!["src/lib.rs".into()]
            }
        );
    }

    #[test]
    fn a_window_that_starts_after_every_change_is_inactive() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        commit_in(&tree, "src/lib.rs");
        let later = OffsetDateTime::now_utc() + time::Duration::hours(1);
        assert_eq!(activity(&main, later), Activity::Inactive);
    }

    #[test]
    fn a_repo_without_linked_worktrees_is_no_worktrees() {
        let (_base, main) = repo();
        assert_eq!(activity(&main, hour_ago()), Activity::NoWorktrees);
    }

    #[test]
    fn a_plain_directory_is_not_git() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(activity(dir.path(), hour_ago()), Activity::NotGit);
    }

    #[test]
    fn a_linked_worktree_is_not_a_main_checkout() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        assert_eq!(activity(&tree, hour_ago()), Activity::NotGit);
    }

    #[test]
    fn upkeep_only_changes_do_not_select_the_project() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        commit_in(&tree, ".bee/state.json");
        commit_in(&tree, "docs/knowledge/area.md");
        assert_eq!(activity(&main, hour_ago()), Activity::Inactive);
    }

    #[test]
    fn an_untouched_dirty_file_in_a_linked_worktree_selects_with_its_name() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        std::fs::write(tree.join("scratch.txt"), "wip").unwrap();
        assert_eq!(
            activity(&main, hour_ago()),
            Activity::Selected {
                linked_worktrees: 1,
                paths: vec!["wt-feat/scratch.txt".into()]
            }
        );
    }

    fn commit_aged(tree: &Path, file: &str, hours: i64) {
        std::fs::write(tree.join(file), "x").unwrap();
        run(tree, &["add", "."]);
        let when = (OffsetDateTime::now_utc() - time::Duration::hours(hours))
            .unix_timestamp()
            .to_string();
        let stamp = format!("@{when} +0000");
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "commit", "-q", "-m", "aged"])
            .env("GIT_AUTHOR_DATE", &stamp)
            .env("GIT_COMMITTER_DATE", &stamp)
            .current_dir(tree)
            .output()
            .unwrap();
        assert!(out.status.success());
    }

    fn two_days_ago() -> OffsetDateTime {
        OffsetDateTime::now_utc() - time::Duration::hours(48)
    }

    #[test]
    fn a_linked_branch_commit_inside_48_hours_selects_and_at_49_hours_does_not() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        commit_aged(&tree, "fresh.rs", 47);
        assert_eq!(
            activity(&main, two_days_ago()),
            Activity::Selected {
                linked_worktrees: 1,
                paths: vec!["fresh.rs".into()]
            }
        );
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        commit_aged(&tree, "stale.rs", 49);
        assert_eq!(activity(&main, two_days_ago()), Activity::Inactive);
    }

    #[test]
    fn an_untracked_file_last_touched_before_the_window_does_not_select() {
        let (base, main) = repo();
        let tree = linked(base.path(), &main);
        let file = tree.join("old-scratch.txt");
        std::fs::write(&file, "wip").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(49 * 3600))
            .unwrap();
        assert_eq!(activity(&main, two_days_ago()), Activity::Inactive);
        std::fs::write(tree.join("new-scratch.txt"), "wip").unwrap();
        assert_eq!(
            activity(&main, two_days_ago()),
            Activity::Selected {
                linked_worktrees: 1,
                paths: vec!["wt-feat/new-scratch.txt".into()]
            }
        );
    }

    #[test]
    fn a_config_with_the_retired_timer_keys_loads_with_the_48_hour_window() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[worktree_sweep]\nenabled = true\ninterval_hours = 6\n",
        )
        .unwrap();
        let config = crate::config::Config::load_from(&path);
        assert_eq!(config.worktree_sweep.since_hours, 48);
        assert_eq!(config.worktree_sweep.older_than_days, 30);
        let strict: crate::config::Config =
            toml::from_str("[worktree_sweep]\nenabled = true\ninterval_hours = 6\n").unwrap();
        assert_eq!(strict.worktree_sweep, config.worktree_sweep);
    }
}

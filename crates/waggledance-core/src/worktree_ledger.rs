use crate::worktree_owner::{Hold, LeaderState, Ownership};
use crate::worktree_sweep::{git, git_failure};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Promoted,
    InFlight,
    Unknown,
    Unpromoted,
    Orphaned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunRef {
    pub id: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeFacts {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub ahead: u32,
    pub dirty: bool,
    pub last_commit_at: Option<String>,
    pub owner: Ownership,
    pub newest_run: Option<RunRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorktreeRow {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub feature: Option<String>,
    pub ahead: u32,
    pub dirty: bool,
    pub last_commit_at: Option<String>,
    pub verdict: Verdict,
    pub runs: Vec<RunRef>,
    pub reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holds: Vec<Hold>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub leaders: Vec<LeaderState>,
}

impl WorktreeRow {
    pub fn kept(&self) -> bool {
        matches!(self.verdict, Verdict::InFlight | Verdict::Unknown)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawWorktree {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub ahead: u32,
    pub dirty: bool,
    pub last_commit_at: Option<String>,
}

pub fn feature_of(branch: Option<&str>) -> Option<String> {
    branch?
        .strip_prefix("wt/")
        .filter(|f| !f.is_empty())
        .map(str::to_string)
}

pub fn classify(facts: &WorktreeFacts) -> (Verdict, String) {
    if !facts.owner.live.is_empty() {
        return (Verdict::InFlight, facts.owner.live.join(" "));
    }
    if !facts.owner.unclear.is_empty() {
        let why = facts.owner.unclear.join(" ");
        return (
            Verdict::Unknown,
            format!("Its owner is not certain, so keep it. {why}"),
        );
    }
    let (verdict, base) = if facts.dirty {
        (
            Verdict::Orphaned,
            "It has uncommitted changes and no live owner.",
        )
    } else if facts.ahead > 0 {
        (
            Verdict::Unpromoted,
            "Its commits are not on main and no live owner holds it.",
        )
    } else {
        (
            Verdict::Promoted,
            "Its branch is already on main, so the worktree is residue.",
        )
    };
    let lost = facts
        .newest_run
        .as_ref()
        .filter(|r| r.status == "lost")
        .filter(|_| matches!(verdict, Verdict::Unpromoted | Verdict::Orphaned));
    match lost {
        Some(run) => (
            verdict,
            format!("{base} Run {} is lost: its leader is gone.", run.id),
        ),
        None => (verdict, base.to_string()),
    }
}

fn git_text(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git(dir, args)?;
    if !out.ok {
        return Err(git_failure(&out));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct Listed {
    path: PathBuf,
    head: Option<String>,
    branch: Option<String>,
    prunable: bool,
}

fn parse_list(text: &str) -> Vec<Listed> {
    text.split("\n\n")
        .filter_map(|block| {
            let mut entry = Listed {
                path: PathBuf::new(),
                head: None,
                branch: None,
                prunable: false,
            };
            let mut seen = false;
            for line in block.lines() {
                if let Some(p) = line.strip_prefix("worktree ") {
                    entry.path = PathBuf::from(p);
                    seen = true;
                } else if let Some(h) = line.strip_prefix("HEAD ") {
                    entry.head = Some(h.to_string());
                } else if let Some(b) = line.strip_prefix("branch ") {
                    entry.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_string());
                } else if line == "prunable" || line.starts_with("prunable ") {
                    entry.prunable = true;
                }
            }
            seen.then_some(entry)
        })
        .collect()
}

pub fn probe(root: &Path) -> Result<Vec<RawWorktree>, String> {
    let list = git_text(root, &["worktree", "list", "--porcelain"])?;
    let listed = parse_list(&list);
    if listed.len() <= 1 {
        return Ok(Vec::new());
    }
    let main_head = git_text(root, &["rev-parse", "HEAD"])?;
    let mut out = Vec::new();
    for entry in listed.into_iter().skip(1) {
        if entry.prunable || !entry.path.is_dir() {
            continue;
        }
        let Some(head) = entry.head else { continue };
        let range = format!("{main_head}..{head}");
        let ahead = git_text(root, &["rev-list", "--count", &range])?
            .parse::<u32>()
            .map_err(|e| format!("git rev-list gave no count: {e}"))?;
        let dirty = !git_text(
            &entry.path,
            &["status", "--porcelain", "--untracked-files=no"],
        )?
        .is_empty();
        let last = git_text(&entry.path, &["log", "-1", "--format=%cI"])?;
        out.push(RawWorktree {
            path: entry.path,
            branch: entry.branch,
            ahead,
            dirty,
            last_commit_at: (!last.is_empty()).then_some(last),
        });
    }
    Ok(out)
}

pub type Owned = (Ownership, Vec<RunRef>);

pub fn ledger(
    root: &Path,
    owners: &dyn Fn(&[RawWorktree]) -> Vec<Owned>,
) -> Result<Vec<WorktreeRow>, String> {
    let raws = probe(root)?;
    let found = owners(&raws);
    Ok(raws
        .into_iter()
        .zip(found)
        .map(|(raw, (owner, runs))| {
            let facts = WorktreeFacts {
                path: raw.path,
                branch: raw.branch,
                ahead: raw.ahead,
                dirty: raw.dirty,
                last_commit_at: raw.last_commit_at,
                owner,
                newest_run: runs.first().cloned(),
            };
            let (verdict, reason) = classify(&facts);
            WorktreeRow {
                feature: feature_of(facts.branch.as_deref()),
                path: facts.path,
                branch: facts.branch,
                ahead: facts.ahead,
                dirty: facts.dirty,
                last_commit_at: facts.last_commit_at,
                verdict,
                runs,
                reason,
                holds: facts.owner.holds,
                leaders: facts.owner.leaders,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree_owner::Evidence;

    fn facts() -> WorktreeFacts {
        WorktreeFacts {
            path: PathBuf::from("/p/wt"),
            branch: Some("wt/demo".into()),
            ahead: 0,
            dirty: false,
            last_commit_at: None,
            owner: Ownership::default(),
            newest_run: None,
        }
    }

    fn held() -> Ownership {
        Ownership {
            live: vec!["held".into()],
            ..Ownership::default()
        }
    }

    fn lost() -> Option<RunRef> {
        Some(RunRef {
            id: "run-9".into(),
            status: "lost".into(),
        })
    }

    #[test]
    fn live_owner_wins_over_dirty_and_ahead() {
        let f = WorktreeFacts {
            owner: held(),
            dirty: true,
            ahead: 4,
            ..facts()
        };
        assert_eq!(classify(&f).0, Verdict::InFlight);
    }

    #[test]
    fn dirty_beats_ahead_and_clean_ahead_is_unpromoted() {
        let dirty = WorktreeFacts {
            dirty: true,
            ahead: 2,
            ..facts()
        };
        assert_eq!(classify(&dirty).0, Verdict::Orphaned);
        let ahead = WorktreeFacts {
            ahead: 2,
            ..facts()
        };
        assert_eq!(classify(&ahead).0, Verdict::Unpromoted);
        assert_eq!(classify(&facts()).0, Verdict::Promoted);
    }

    #[test]
    fn a_lost_run_is_named_only_on_unpromoted_or_orphaned_rows() {
        let unpromoted = WorktreeFacts {
            ahead: 1,
            newest_run: lost(),
            ..facts()
        };
        let (_, reason) = classify(&unpromoted);
        assert!(reason.contains("run-9") && reason.contains("leader is gone"));
        let orphaned = WorktreeFacts {
            dirty: true,
            newest_run: lost(),
            ..facts()
        };
        assert!(classify(&orphaned).1.contains("run-9"));
        let promoted = WorktreeFacts {
            newest_run: lost(),
            ..facts()
        };
        assert!(!classify(&promoted).1.contains("run-9"));
        let live = WorktreeFacts {
            owner: held(),
            newest_run: lost(),
            ..facts()
        };
        assert!(!classify(&live).1.contains("run-9"));
    }

    #[test]
    fn feature_strips_only_a_wt_prefix() {
        assert_eq!(feature_of(Some("wt/demo")), Some("demo".into()));
        assert_eq!(feature_of(Some("main")), None);
        assert_eq!(feature_of(None), None);
    }

    #[test]
    fn verdict_serializes_snake_case() {
        assert_eq!(
            serde_json::to_string(&Verdict::InFlight).unwrap(),
            "\"in_flight\""
        );
    }

    fn plain_canonical(path: &Path) -> PathBuf {
        let canonical = std::fs::canonicalize(path).unwrap();
        match canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            Some(plain) if cfg!(windows) => PathBuf::from(plain),
            _ => canonical,
        }
    }

    fn git_ok(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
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

    fn add_worktree(root: &Path, feature: &str) -> PathBuf {
        let wt = root.parent().unwrap().join(feature);
        let branch = format!("wt/{feature}");
        git_ok(
            root,
            &["worktree", "add", "-q", "-b", &branch, wt.to_str().unwrap()],
        );
        wt
    }

    fn commit_file(dir: &Path, body: &str, msg: &str) {
        std::fs::write(dir.join("f.txt"), body).unwrap();
        git_ok(dir, &["commit", "-q", "-am", msg]);
    }

    fn write_live_session(worktree: &Path) {
        let fmt = &time::format_description::well_known::Rfc3339;
        let stamp = time::OffsetDateTime::now_utc().format(fmt).unwrap();
        let dir = worktree.join(".bee/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "id": "s1",
            "started_at": stamp,
            "last_heartbeat": stamp,
            "workspace_id": "main",
            "source": "startup",
        });
        std::fs::write(dir.join("s1.json"), record.to_string()).unwrap();
    }

    struct Fleet {
        _dir: tempfile::TempDir,
        root: PathBuf,
    }

    fn fleet() -> Fleet {
        let dir = tempfile::tempdir().unwrap();
        let root = plain_canonical(dir.path()).join("main");
        std::fs::create_dir(&root).unwrap();
        git_ok(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("f.txt"), "base\n").unwrap();
        git_ok(&root, &["add", "f.txt"]);
        git_ok(&root, &["commit", "-q", "-m", "base"]);

        let done = add_worktree(&root, "done");
        commit_file(&done, "done\n", "done work");
        git_ok(&root, &["merge", "-q", "--ff-only", "wt/done"]);

        let ahead = add_worktree(&root, "ahead");
        commit_file(&ahead, "ahead\n", "unmerged work");

        let dirty = add_worktree(&root, "dirty");
        std::fs::write(dirty.join("f.txt"), "edited\n").unwrap();

        let held = add_worktree(&root, "held");
        std::fs::write(held.join("f.txt"), "held edit\n").unwrap();
        write_live_session(&held);

        Fleet { _dir: dir, root }
    }

    fn run_ref(id: &str, status: &str) -> RunRef {
        RunRef {
            id: id.into(),
            status: status.into(),
        }
    }

    fn real_owner(raws: &[RawWorktree]) -> Vec<(Ownership, Vec<RunRef>)> {
        let now = time::OffsetDateTime::now_utc();
        let owners = Evidence::read(Path::new("/nowhere"), now, Ok(Vec::new())).resolve(raws);
        let runs = raws
            .iter()
            .map(|raw| match feature_of(raw.branch.as_deref()).as_deref() {
                Some("ahead") => vec![run_ref("run-lost", "lost"), run_ref("run-old", "done")],
                Some("dirty") => vec![run_ref("run-done", "done"), run_ref("run-lost-old", "lost")],
                _ => Vec::new(),
            });
        owners.into_iter().zip(runs).collect()
    }

    fn nobody(raws: &[RawWorktree]) -> Vec<(Ownership, Vec<RunRef>)> {
        vec![Default::default(); raws.len()]
    }

    fn row<'a>(rows: &'a [WorktreeRow], feature: &str) -> &'a WorktreeRow {
        rows.iter()
            .find(|r| r.feature.as_deref() == Some(feature))
            .unwrap_or_else(|| panic!("no row for {feature}: {rows:?}"))
    }

    #[test]
    fn a_real_git_fleet_yields_each_of_the_four_verdicts() {
        let fleet = fleet();
        let rows = ledger(&fleet.root, &real_owner).unwrap();
        assert_eq!(rows.len(), 4, "{rows:?}");

        let done = row(&rows, "done");
        assert_eq!(done.verdict, Verdict::Promoted);
        assert_eq!((done.ahead, done.dirty), (0, false));
        assert_eq!(done.branch.as_deref(), Some("wt/done"));
        assert!(done.last_commit_at.is_some());

        let ahead = row(&rows, "ahead");
        assert_eq!(ahead.verdict, Verdict::Unpromoted);
        assert_eq!((ahead.ahead, ahead.dirty), (1, false));

        let dirty = row(&rows, "dirty");
        assert_eq!(dirty.verdict, Verdict::Orphaned);
        assert_eq!((dirty.ahead, dirty.dirty), (0, true));

        let held = row(&rows, "held");
        assert_eq!(held.verdict, Verdict::InFlight);
        assert!(held.dirty);
    }

    #[test]
    fn only_a_lost_newest_run_is_named_in_the_reason() {
        let fleet = fleet();
        let rows = ledger(&fleet.root, &real_owner).unwrap();
        let ahead = row(&rows, "ahead");
        assert!(ahead.reason.contains("run-lost"), "{}", ahead.reason);
        assert_eq!(ahead.runs[0].id, "run-lost");
        assert_eq!(ahead.runs.len(), 2);
        let dirty = row(&rows, "dirty");
        assert!(!dirty.reason.contains("run-lost-old"), "{}", dirty.reason);
        assert!(!dirty.reason.contains("leader is gone"), "{}", dirty.reason);
    }

    #[test]
    fn the_main_checkout_never_appears_in_the_ledger() {
        let fleet = fleet();
        let rows = ledger(&fleet.root, &nobody).unwrap();
        assert!(rows.iter().all(|r| r.path != fleet.root), "{rows:?}");
        assert!(rows.iter().all(|r| r.branch.as_deref() != Some("main")));
    }

    #[test]
    fn a_repo_without_linked_worktrees_has_an_empty_ledger() {
        let dir = tempfile::tempdir().unwrap();
        let root = plain_canonical(dir.path());
        git_ok(&root, &["init", "-q", "-b", "main"]);
        git_ok(&root, &["commit", "-q", "--allow-empty", "-m", "base"]);
        assert_eq!(probe(&root).unwrap(), Vec::new());
    }

    #[test]
    fn a_non_git_root_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(probe(dir.path()).is_err());
        assert!(ledger(dir.path(), &nobody).is_err());
    }

    #[test]
    fn a_worktree_whose_directory_is_gone_is_skipped() {
        let fleet = fleet();
        std::fs::remove_dir_all(fleet.root.parent().unwrap().join("ahead")).unwrap();
        let rows = ledger(&fleet.root, &nobody).unwrap();
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows.iter().all(|r| r.feature.as_deref() != Some("ahead")));
    }
}

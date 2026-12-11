use crate::bee::read_snapshot;
use crate::worktree_sweep::{git, git_failure};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Promoted,
    InFlight,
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
    pub live_owner: bool,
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
    let (verdict, base) = if facts.live_owner {
        (Verdict::InFlight, "A live owner holds this worktree.")
    } else if facts.dirty {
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

pub fn ledger(
    root: &Path,
    owner: &dyn Fn(&RawWorktree) -> (bool, Vec<RunRef>),
) -> Result<Vec<WorktreeRow>, String> {
    Ok(probe(root)?
        .into_iter()
        .map(|raw| {
            let (live_owner, runs) = owner(&raw);
            let facts = WorktreeFacts {
                path: raw.path,
                branch: raw.branch,
                ahead: raw.ahead,
                dirty: raw.dirty,
                last_commit_at: raw.last_commit_at,
                live_owner,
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
            }
        })
        .collect())
}

pub fn bee_session_live(worktree: &Path) -> bool {
    read_snapshot(worktree).sessions.iter().any(|s| s.live)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> WorktreeFacts {
        WorktreeFacts {
            path: PathBuf::from("/p/wt"),
            branch: Some("wt/demo".into()),
            ahead: 0,
            dirty: false,
            last_commit_at: None,
            live_owner: false,
            newest_run: None,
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
            live_owner: true,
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
            live_owner: true,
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
}

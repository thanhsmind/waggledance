use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use waggledance_core::worktree_ledger::{self, RawWorktree, RunRef, WorktreeRow};
use waggledance_core::worktree_owner::{self, Evidence, OpenRun, Ownership};
use waggledance_core::Engine;

use crate::orchestrate::PASEO_PANE_PREFIX;
use crate::paseo;

const RUNS_KEPT: usize = 3;
const RUN_SCAN: usize = 200;

fn store_home() -> Option<PathBuf> {
    paseo::paseo_home(std::env::var_os("PASEO_HOME"))
}

fn leader_of(pane_id: &str) -> Option<&str> {
    pane_id
        .strip_prefix(PASEO_PANE_PREFIX)
        .filter(|l| !l.is_empty() && *l != "pending")
}

pub(crate) fn leader_session(home: Option<&Path>, pane_id: &str) -> Option<String> {
    paseo::record_status(home?, leader_of(pane_id)?).1
}

pub(crate) fn run_session(pane_id: &str) -> Option<String> {
    leader_session(store_home().as_deref(), pane_id)
}

fn listing_only(request_id: Option<&str>, project_id: &str) -> bool {
    let prefix = format!("upkeep-{project_id}-{}-", crate::worktree_sweep::KIND);
    request_id.is_some_and(|id| id.starts_with(&prefix))
}

fn open_runs(
    engine: &Engine,
    project_id: &str,
    home: Option<&Path>,
    now: OffsetDateTime,
) -> waggledance_core::Result<Vec<OpenRun>> {
    let stamp = now.format(&Rfc3339).unwrap_or_default();
    let mut out = Vec::new();
    for record in engine.list_open_runs()? {
        let run = record.run;
        if run.project_id != project_id
            || run.status == "queued"
            || paseo::is_steer(&run.task)
            || listing_only(record.request_id.as_deref(), project_id)
        {
            continue;
        }
        let leader = leader_of(&run.pane_id);
        let (leader_status, session) = match (home, leader) {
            (Some(home), Some(id)) => paseo::record_status(home, id),
            _ => (None, None),
        };
        let held = match leader {
            Some(id) => engine.live_hold(id, &stamp)?,
            None => None,
        };
        let (waiting_for, waiting_until) = held.map(|h| (h.why, h.until)).unzip();
        out.push(OpenRun {
            feature: engine.run_feature(&run.id)?,
            started_at: OffsetDateTime::parse(&run.created_at, &Rfc3339).ok(),
            leader: leader.map(str::to_string),
            leader_status,
            session,
            waiting_for,
            waiting_until,
            id: run.id,
            status: run.status,
        });
    }
    Ok(out)
}

fn runs_by_feature(engine: &Engine, project_id: &str) -> Vec<(String, RunRef)> {
    engine
        .list_runs(project_id, RUN_SCAN)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|run| {
            let feature = engine.run_feature(&run.id).ok().flatten()?;
            Some((
                feature,
                RunRef {
                    id: run.id,
                    status: run.status,
                },
            ))
        })
        .collect()
}

pub(crate) fn worktree_rows_at(
    engine: &Engine,
    project_id: &str,
    root: &Path,
    home: Option<&Path>,
    now: OffsetDateTime,
) -> Result<Vec<WorktreeRow>, String> {
    let owners = |raws: &[RawWorktree]| -> Vec<(Ownership, Vec<RunRef>)> {
        if raws.is_empty() {
            return Vec::new();
        }
        let runs = open_runs(engine, project_id, home, now).map_err(|e| e.to_string());
        let known = runs_by_feature(engine, project_id);
        let recent = raws.iter().map(|raw| {
            let feature = worktree_ledger::feature_of(raw.branch.as_deref());
            known
                .iter()
                .filter(|(f, _)| Some(f) == feature.as_ref())
                .take(RUNS_KEPT)
                .map(|(_, run)| run.clone())
                .collect()
        });
        Evidence::read(root, now, runs)
            .resolve(raws)
            .into_iter()
            .zip(recent)
            .collect()
    };
    worktree_ledger::ledger(root, &owners)
}

pub(crate) fn worktree_rows(
    engine: &Engine,
    project_id: &str,
    root: &Path,
) -> Result<Vec<WorktreeRow>, String> {
    let home = store_home();
    worktree_rows_at(
        engine,
        project_id,
        root,
        home.as_deref(),
        OffsetDateTime::now_utc(),
    )
}

pub(crate) fn session_holds_work(root: &Path, session: &str) -> bool {
    worktree_owner::read_holds(root, OffsetDateTime::now_utc())
        .live
        .iter()
        .any(|h| h.unclear.is_none() && h.session.as_deref() == Some(session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use waggledance_core::domain::Run;
    use waggledance_core::worktree_ledger::Verdict;
    use waggledance_core::{Config, SqliteStore};

    const SESSION: &str = "2afd59a3-7c7f-426a-8f74-e3efc6004f44";
    const AT_1648: &str = "2027-01-02T09:48:00Z";

    struct Replay {
        dir: tempfile::TempDir,
        root: PathBuf,
        engine: Engine,
        project: String,
    }

    fn sh(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_COMMITTER_DATE", "2027-01-02T09:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    fn write(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn hold(holder: &str, feature: &str, released: Option<&str>) -> Value {
        json!({
            "path": "internal/webui/trash.go",
            "holder": holder,
            "feature": feature,
            "session": SESSION,
            "cell": "trash-1",
            "ttl_seconds": 3600,
            "mirrored_at": "2027-01-02T09:47:16.365Z",
            "released_at": released
        })
    }

    impl Replay {
        fn holds(&self, holds: &[Value]) {
            write(
                &self.root.join(".bee/runtime/cross-worktree-holds.json"),
                &json!({ "holds": holds }).to_string(),
            );
        }

        fn run(&self, status: &str) {
            let run = Run {
                id: "run-02398cb89c29c1f0".into(),
                project_id: self.project.clone(),
                pane_id: "paseo:lead".into(),
                preset_label: None,
                task: "t".into(),
                baseline: String::new(),
                marker: String::new(),
                status: status.into(),
                created_at: "2027-01-02T09:31:55Z".into(),
                updated_at: "2027-01-02T09:31:55Z".into(),
            };
            self.engine.insert_run(&run, None).unwrap();
        }

        fn rows(&self, at: &str) -> Vec<WorktreeRow> {
            let now = OffsetDateTime::parse(at, &Rfc3339).unwrap();
            let home = self.dir.path().join("paseo");
            worktree_rows_at(&self.engine, &self.project, &self.root, Some(&home), now).unwrap()
        }

        fn row(&self, at: &str, feature: &str) -> WorktreeRow {
            let found = self.rows(at);
            found
                .into_iter()
                .find(|r| r.feature.as_deref() == Some(feature))
                .unwrap()
        }
    }

    fn replay() -> Replay {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap().join("main");
        std::fs::create_dir(&root).unwrap();
        sh(&root, &["init", "-q", "-b", "main"]);
        write(&root.join("f.txt"), "base\n");
        sh(&root, &["add", "f.txt"]);
        sh(&root, &["commit", "-q", "-m", "base"]);
        for feature in ["goglbe-web-trash", "old-vimeo"] {
            let tree = root.parent().unwrap().join(feature);
            let branch = format!("wt/{feature}");
            sh(
                &root,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    &branch,
                    tree.to_str().unwrap(),
                ],
            );
            write(&tree.join("f.txt"), feature);
            sh(&tree, &["commit", "-q", "-am", "work"]);
        }
        write(
            &root.parent().unwrap().join("goglbe-web-trash/f.txt"),
            "dirty",
        );
        write(
            &root.join(".bee/cells/trash-1.json"),
            &json!({ "id": "trash-1", "status": "claimed", "trace": { "worker": "tsrv3" } })
                .to_string(),
        );
        write(
            &dir.path().join("paseo/agents/p/lead.json"),
            &json!({ "lastStatus": "idle", "persistence": { "sessionId": SESSION } }).to_string(),
        );
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        let project = engine.register(&root, Some("tools")).unwrap().id;
        Replay {
            dir,
            root,
            engine,
            project,
        }
    }

    #[test]
    fn replaying_1648_shows_the_branch_owned_and_the_leader_waiting_for_trash_1() {
        let r = replay();
        r.run("working");
        r.holds(&[hold("goglbe-web-trash", "goglbe-web-trash", None)]);
        let row = r.row(AT_1648, "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::InFlight, "{}", row.reason);
        assert!(row.dirty && row.ahead == 1);
        assert_eq!(
            row.holds[0].until.as_deref(),
            Some("2027-01-02T10:47:16.365Z")
        );
        let leader = &row.leaders[0];
        assert_eq!(leader.run_status, "working");
        assert_eq!(leader.leader_status.as_deref(), Some("idle"));
        assert_eq!(
            leader.waiting_for.as_deref(),
            Some("worker tsrv3 on cell trash-1")
        );
        assert_eq!(r.row(AT_1648, "old-vimeo").verdict, Verdict::Unpromoted);
    }

    #[test]
    fn a_released_or_expired_hold_sends_the_branch_back_to_run_and_git() {
        let r = replay();
        let released = hold(
            "goglbe-web-trash",
            "goglbe-web-trash",
            Some("2027-01-02T09:49:50Z"),
        );
        r.holds(&[released]);
        let row = r.row("2027-01-02T09:51:00Z", "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::Orphaned);
        r.holds(&[hold("goglbe-web-trash", "goglbe-web-trash", None)]);
        let row = r.row("2027-01-02T10:48:00Z", "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::Orphaned);
        r.run("working");
        let row = r.row("2027-01-02T10:48:00Z", "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::InFlight, "{}", row.reason);
    }

    #[test]
    fn unreadable_or_ambiguous_holds_keep_the_branch_and_say_why() {
        let r = replay();
        let file = r.root.join(".bee/runtime/cross-worktree-holds.json");
        write(&file, "{ broken");
        for row in r.rows(AT_1648) {
            assert_eq!(row.verdict, Verdict::Unknown);
            assert!(row.reason.contains("not valid JSON"), "{}", row.reason);
        }
        r.holds(&[hold("old-vimeo", "goglbe-web-trash", None)]);
        for row in r.rows(AT_1648) {
            assert_eq!(row.verdict, Verdict::Unknown);
            assert!(row.reason.contains("matches 2 worktrees"), "{}", row.reason);
        }
        let mut undated = hold("goglbe-web-trash", "goglbe-web-trash", None);
        undated["mirrored_at"] = json!("soon");
        r.holds(&[undated]);
        let row = r.row(AT_1648, "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::Unknown, "{}", row.reason);
        assert_eq!(r.row(AT_1648, "old-vimeo").verdict, Verdict::Unpromoted);
    }

    #[test]
    fn an_open_run_without_a_feature_never_proves_a_branch_ownerless() {
        let r = replay();
        r.run("working");
        for row in r.rows(AT_1648) {
            assert_eq!(row.verdict, Verdict::Unknown, "{}", row.reason);
            assert!(row.reason.contains("names no feature"), "{}", row.reason);
        }
    }

    #[test]
    fn a_live_session_in_main_bound_to_the_lane_owns_its_worktree() {
        let r = replay();
        write(
            &r.root.join(".bee/sessions/s1.json"),
            &json!({ "id": "s1", "workspace_id": "main", "lane": "goglbe-web-trash",
                     "last_heartbeat": "2027-01-02T09:40:00Z" })
            .to_string(),
        );
        let row = r.row(AT_1648, "goglbe-web-trash");
        assert_eq!(row.verdict, Verdict::InFlight, "{}", row.reason);
    }

    #[test]
    fn a_leader_whose_session_has_a_live_hold_is_not_free_to_archive() {
        let r = replay();
        let home = r.dir.path().join("paseo");
        let session = leader_session(Some(&home), "paseo:lead").unwrap();
        assert_eq!(session, SESSION);
        assert_eq!(leader_session(Some(&home), "paseo:pending"), None);
        let now = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
        let mut live = hold("goglbe-web-trash", "goglbe-web-trash", None);
        live["mirrored_at"] = json!(now);
        r.holds(&[live.clone()]);
        assert!(session_holds_work(&r.root, &session));
        assert!(!session_holds_work(&r.root, "other"));
        live["released_at"] = json!(now);
        r.holds(&[live]);
        assert!(!session_holds_work(&r.root, &session));
    }

    #[test]
    fn only_the_listing_sweep_run_is_left_out_of_the_owners() {
        assert!(listing_only(
            Some("upkeep-p-worktree-sweep-2027-01-02"),
            "p"
        ));
        assert!(!listing_only(Some("upkeep-p-knowledge-2027-01-02"), "p"));
        assert!(!listing_only(None, "p"));
    }
}

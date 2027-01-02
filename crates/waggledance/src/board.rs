use crate::orchestrate::PASEO_PANE_PREFIX;
use crate::ownership::worktree_rows;
use crate::paseo;
use anyhow::Result;
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use waggledance_core::config::registry_db_path;
use waggledance_core::domain::{PermissionRequest, RunRecord, UnansweredQuestion};
use waggledance_core::worktree_ledger::Verdict;
use waggledance_core::worktree_owner::LeaderState;
use waggledance_core::{Config, Engine, SqliteStore};

const ASK_SUMMARY_CHARS: usize = 200;
const ROLE_LABEL: &str = "waggledance.role";
const RUN_LABEL: &str = "waggledance.run";
const FLEET_PROJECT: &str = "waggledance";
const UNPROMOTED_BUDGET: Duration = Duration::from_millis(1500);

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Board {
    role: &'static str,
    project_id: Option<String>,
    run_id: Option<String>,
    requests: Vec<Request>,
    asks: Vec<Ask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unpromoted: Option<Vec<Unpromoted>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    unpromoted_truncated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kept: Vec<Kept>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Kept {
    project_id: String,
    branches: Vec<String>,
    verdict: Verdict,
    reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    leaders: Vec<LeaderState>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct FleetTrees {
    unpromoted: Vec<Unpromoted>,
    kept: Vec<Kept>,
    truncated: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Unpromoted {
    project_id: String,
    branch: Option<String>,
    verdict: Verdict,
    ahead: u32,
    reason: String,
    answer: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Request {
    corr: Option<String>,
    run_id: String,
    project_id: String,
    summary: String,
    status: String,
    updated_at: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Ask {
    id: String,
    corr: String,
    run_id: Option<String>,
    project_id: Option<String>,
    kind: &'static str,
    summary: String,
    req_id: Option<String>,
    sent_at: String,
    answer_with: String,
}

pub fn run(json: bool, cwd: Option<PathBuf>, agent_id: Option<String>) -> Result<()> {
    let engine = Engine::new(SqliteStore::open(&registry_db_path())?, Config::load());
    let agent_id = agent_id.or_else(|| env_value("PASEO_AGENT_ID"));
    let cwd = match cwd {
        Some(cwd) => cwd,
        None => std::env::current_dir()?,
    };
    let board = read(&engine, &cwd, agent_id.as_deref())?;
    if json {
        println!("{}", serde_json::to_string(&board)?);
    } else {
        print!("{}", plain(&board));
    }
    Ok(())
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn read(engine: &Engine, cwd: &Path, agent_id: Option<&str>) -> Result<Board> {
    let panes = match agent_id {
        Some(id) => engine.runs_on_pane(&format!("{PASEO_PANE_PREFIX}{id}"))?,
        None => Vec::new(),
    };
    let labels = agent_id.and_then(|id| {
        let home = paseo::paseo_home(std::env::var_os("PASEO_HOME"))?;
        record_labels(&home, id)
    });
    let (leader, run_id) = resolve_role(
        env_value("WAGGLEDANCE_ROLE").as_deref(),
        panes.first().map(|run| run.id.as_str()),
        env_value("WAGGLEDANCE_RUN_ID").as_deref(),
        labels.as_ref(),
    );
    let roots: Vec<(String, PathBuf)> = engine
        .list_projects()?
        .into_iter()
        .map(|p| {
            let root = std::fs::canonicalize(&p.root_path).unwrap_or(p.root_path);
            (p.id, root)
        })
        .collect();
    let open = engine.list_open_runs()?;
    let questions = engine.unanswered_questions()?;
    let permissions = engine.open_permission_requests()?;
    let asks = build_asks(
        &questions,
        &permissions,
        &open,
        |corr| {
            engine
                .runs_for_corr(corr)
                .ok()
                .and_then(|runs| runs.into_iter().next())
                .map(|r| (r.run.id, r.run.project_id))
        },
        |corr| engine.project_for_corr(corr).ok().flatten(),
    );
    let project_id = project_for_cwd(cwd, &roots);
    let mut requests = build_requests(&open);
    let mut asks = asks;
    if project_id.as_deref() != Some(FLEET_PROJECT) {
        let mine = |row: Option<&str>| row.is_some() && row == project_id.as_deref();
        requests.retain(|r| mine(Some(&r.project_id)));
        asks.retain(|a| mine(a.project_id.as_deref()));
    }
    let trees = if leader {
        FleetTrees::default()
    } else {
        fleet_unpromoted(engine, UNPROMOTED_BUDGET)
    };
    Ok(Board {
        role: if leader { "leader" } else { "supervisor" },
        project_id,
        run_id: if leader { run_id } else { None },
        requests,
        asks,
        unpromoted: (!leader).then_some(trees.unpromoted),
        unpromoted_truncated: trees.truncated,
        kept: trees.kept,
    })
}

fn fleet_unpromoted(engine: &Engine, budget: Duration) -> FleetTrees {
    let started = Instant::now();
    let mut out = FleetTrees::default();
    for project in engine.list_projects().unwrap_or_default() {
        if started.elapsed() >= budget {
            out.truncated = true;
            return out;
        }
        let Ok(rows) = worktree_rows(engine, &project.id, &project.root_path) else {
            continue;
        };
        for row in rows {
            let name = row.branch.clone().unwrap_or_else(|| {
                row.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            if row.verdict == Verdict::InFlight
                || (row.verdict == Verdict::Unknown && (row.dirty || row.ahead > 0))
            {
                let same = out.kept.iter_mut().find(|k| {
                    k.project_id == project.id && k.verdict == row.verdict && k.reason == row.reason
                });
                match same {
                    Some(kept) => kept.branches.push(name),
                    None => out.kept.push(Kept {
                        project_id: project.id.clone(),
                        branches: vec![name],
                        verdict: row.verdict,
                        reason: row.reason,
                        leaders: row.leaders,
                    }),
                }
                continue;
            }
            if !matches!(row.verdict, Verdict::Unpromoted | Verdict::Orphaned) {
                continue;
            }
            out.unpromoted.push(Unpromoted {
                answer: format!(
                    "waggledance dispatch --project {} --leader --task \"merge or drop {name}: {}\"",
                    project.id, row.reason
                ),
                project_id: project.id.clone(),
                branch: row.branch,
                verdict: row.verdict,
                ahead: row.ahead,
                reason: row.reason,
            });
        }
    }
    out
}

fn leader_line(state: &LeaderState) -> String {
    let mut line = format!(
        "run {} {}, leader {}",
        state.run_id,
        state.run_status,
        state.leader_status.as_deref().unwrap_or("state unknown")
    );
    if let Some(why) = &state.waiting_for {
        line.push_str(&format!(", waiting for {why}"));
        if let Some(until) = &state.waiting_until {
            line.push_str(&format!(" until {until}"));
        }
    }
    line
}

fn record_labels(home: &Path, id: &str) -> Option<Map<String, Value>> {
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        return None;
    }
    std::fs::read_dir(home.join("agents"))
        .ok()?
        .flatten()
        .find_map(|dir| std::fs::read_to_string(dir.path().join(format!("{id}.json"))).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())?
        .get("labels")?
        .as_object()
        .cloned()
}

fn resolve_role(
    env_role: Option<&str>,
    pane_run: Option<&str>,
    env_run: Option<&str>,
    labels: Option<&Map<String, Value>>,
) -> (bool, Option<String>) {
    let label = |key: &str| labels.and_then(|l| l.get(key)).and_then(Value::as_str);
    let leader =
        env_role == Some("leader") || pane_run.is_some() || label(ROLE_LABEL) == Some("leader");
    let run_id = pane_run
        .or(env_run)
        .or_else(|| label(RUN_LABEL))
        .map(str::to_string);
    (leader, run_id)
}

fn worktree_main(path: &Path) -> Option<PathBuf> {
    let (holder, file) = path
        .ancestors()
        .map(|dir| (dir, dir.join(".git")))
        .find(|(_, git)| git.exists())?;
    if !file.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&file).ok()?;
    let target = Path::new(text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim());
    let target = if target.is_relative() {
        holder.join(target)
    } else {
        target.to_path_buf()
    };
    let worktrees = target.ancestors().find(|dir| {
        dir.file_name().is_some_and(|n| n == "worktrees")
            && dir
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == ".git")
    })?;
    let main = worktrees.parent()?.parent()?;
    Some(main.join(path.strip_prefix(holder).ok()?))
}

fn project_for_cwd(cwd: &Path, roots: &[(String, PathBuf)]) -> Option<String> {
    let cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let mapped = worktree_main(&cwd).unwrap_or(cwd);
    roots
        .iter()
        .filter(|(_, root)| mapped.starts_with(root))
        .max_by_key(|(_, root)| root.components().count())
        .map(|(id, _)| id.clone())
}

fn corr_of(request_id: &str) -> Option<&str> {
    request_id.split(':').next().filter(|corr| !corr.is_empty())
}

fn build_requests(open: &[RunRecord]) -> Vec<Request> {
    open.iter()
        .filter(|r| !paseo::is_steer(&r.run.task))
        .map(|r| Request {
            corr: r
                .request_id
                .as_deref()
                .and_then(corr_of)
                .map(str::to_string),
            run_id: r.run.id.clone(),
            project_id: r.run.project_id.clone(),
            summary: crate::mcp::task_summary(&r.run.task),
            status: r.run.status.clone(),
            updated_at: r.run.updated_at.clone(),
        })
        .collect()
}

fn build_asks(
    questions: &[UnansweredQuestion],
    permissions: &[PermissionRequest],
    open: &[RunRecord],
    newest_run: impl Fn(&str) -> Option<(String, String)>,
    project_of: impl Fn(&str) -> Option<String>,
) -> Vec<Ask> {
    let mut asks: Vec<Ask> = questions
        .iter()
        .map(|q| Ask {
            id: format!("q-{}", q.seq),
            corr: q.corr.clone(),
            run_id: newest_run(&q.corr).map(|(run, _)| run),
            project_id: Some(q.project_id.clone()),
            kind: "question",
            summary: q
                .body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or_default()
                .chars()
                .take(ASK_SUMMARY_CHARS)
                .collect(),
            req_id: None,
            sent_at: q.created_at.clone(),
            answer_with: format!("waggledance task {} reply --text \"<answer>\"", q.corr),
        })
        .collect();
    asks.extend(permissions.iter().map(|p| {
        let family = newest_run(&p.corr);
        Ask {
            id: format!("p-{}", p.req_id),
            corr: p.corr.clone(),
            run_id: family.as_ref().map(|(run, _)| run.clone()),
            project_id: project_of(&p.corr).or(family.map(|(_, project)| project)),
            kind: "permission",
            summary: format!("{}: {}", p.tool, p.description),
            req_id: Some(p.req_id.clone()),
            sent_at: p.seen_at.clone(),
            answer_with: format!("waggledance task {} allow --req-id {}", p.corr, p.req_id),
        }
    }));
    asks.extend(
        open.iter()
            .filter(|r| r.run.status == "blocked")
            .map(|r| {
                let corr = r
                    .request_id
                    .as_deref()
                    .and_then(corr_of)
                    .unwrap_or(&r.run.id);
                (r, corr)
            })
            .filter(|(_, corr)| !permissions.iter().any(|p| p.corr == *corr))
            .map(|(r, corr)| Ask {
                id: format!("b-{}", r.run.id),
                corr: corr.to_string(),
                run_id: Some(r.run.id.clone()),
                project_id: Some(r.run.project_id.clone()),
                kind: "permission",
                summary: format!(
                    "leader waits on a permission: {}",
                    crate::mcp::task_summary(&r.run.task)
                ),
                req_id: None,
                sent_at: r.run.updated_at.clone(),
                answer_with: format!(
                    "waggledance task {corr} {}",
                    if has_paseo_leader(&r.run.pane_id) {
                        "allow"
                    } else {
                        "dismiss"
                    }
                ),
            }),
    );
    asks.sort_by(|a, b| a.sent_at.cmp(&b.sent_at));
    asks
}

fn has_paseo_leader(pane_id: &str) -> bool {
    pane_id
        .strip_prefix(crate::orchestrate::PASEO_PANE_PREFIX)
        .is_some_and(|l| !l.is_empty() && l != "pending")
}

fn plain(board: &Board) -> String {
    let mut out = format!(
        "{} · project {}",
        board.role,
        board.project_id.as_deref().unwrap_or("none")
    );
    if let Some(run) = &board.run_id {
        out.push_str(&format!(" · run {run}"));
    }
    out.push_str(&format!("\n\nRequests ({})\n", board.requests.len()));
    for r in &board.requests {
        out.push_str(&format!(
            "  {} {} [{}] {}\n",
            r.corr.as_deref().unwrap_or("-"),
            r.project_id,
            r.status,
            r.summary
        ));
    }
    out.push_str(&format!("\nAsks ({})\n", board.asks.len()));
    for a in &board.asks {
        out.push_str(&format!(
            "  {} {} {}\n    answer: {}\n",
            a.id, a.kind, a.summary, a.answer_with
        ));
    }
    if let Some(list) = &board.unpromoted {
        let more = if board.unpromoted_truncated {
            " (probe stopped at its deadline)"
        } else {
            ""
        };
        out.push_str(&format!("\nUnpromoted worktrees ({}){more}\n", list.len()));
        for u in list {
            out.push_str(&format!(
                "  {} {} {:?} ahead {}: {}\n    answer: {}\n",
                u.project_id,
                u.branch.as_deref().unwrap_or("-"),
                u.verdict,
                u.ahead,
                u.reason,
                u.answer
            ));
        }
    }
    if !board.kept.is_empty() {
        out.push_str(&format!(
            "\nWorktrees to leave alone ({})\n",
            board.kept.len()
        ));
        for k in &board.kept {
            out.push_str(&format!(
                "  {} {} {:?}: {}\n",
                k.project_id,
                k.branches.join(", "),
                k.verdict,
                k.reason
            ));
            for state in &k.leaders {
                out.push_str(&format!("    {}\n", leader_line(state)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::domain::Run;

    fn run(id: &str, status: &str, task: &str, at: &str) -> Run {
        Run {
            id: id.into(),
            project_id: "proj".into(),
            pane_id: format!("paseo:{id}"),
            preset_label: None,
            task: task.into(),
            baseline: String::new(),
            marker: String::new(),
            status: status.into(),
            created_at: at.into(),
            updated_at: at.into(),
        }
    }

    fn record(run: Run, request: Option<&str>) -> RunRecord {
        RunRecord {
            run,
            request_id: request.map(str::to_string),
            caller: None,
            follow_up_of: None,
        }
    }

    fn question(seq: i64, corr: &str, body: &str, at: &str) -> UnansweredQuestion {
        UnansweredQuestion {
            seq,
            corr: corr.into(),
            project_id: "proj".into(),
            body: body.into(),
            created_at: at.into(),
        }
    }

    fn permission(req: &str, corr: &str, at: &str) -> PermissionRequest {
        PermissionRequest {
            req_id: req.into(),
            corr: corr.into(),
            leader_id: "lead".into(),
            tool: "Bash".into(),
            description: "rm -rf x".into(),
            seen_at: at.into(),
            answered_at: None,
            closed_at: None,
        }
    }

    #[test]
    fn linked_worktree_maps_to_its_main_root() {
        let dir = tempfile::tempdir().unwrap();
        let main = std::fs::canonicalize(dir.path()).unwrap().join("main");
        let tree = main.parent().unwrap().join("tree");
        std::fs::create_dir_all(main.join(".git/worktrees/tree")).unwrap();
        std::fs::create_dir_all(tree.join("crates/a")).unwrap();
        std::fs::write(
            tree.join(".git"),
            format!("gitdir: {}\n", main.join(".git/worktrees/tree").display()),
        )
        .unwrap();
        assert_eq!(
            worktree_main(&tree.join("crates/a")),
            Some(main.join("crates/a"))
        );
        assert_eq!(worktree_main(&main), None);
    }

    #[test]
    fn longest_registered_root_wins() {
        let dir = tempfile::tempdir().unwrap();
        let outer = std::fs::canonicalize(dir.path()).unwrap();
        let inner = outer.join("apps/web");
        std::fs::create_dir_all(&inner).unwrap();
        let roots = vec![
            ("outer".to_string(), outer.clone()),
            ("inner".to_string(), inner.clone()),
        ];
        assert_eq!(
            project_for_cwd(&inner.join(".."), &roots).as_deref(),
            Some("outer")
        );
        assert_eq!(project_for_cwd(&inner, &roots).as_deref(), Some("inner"));
        assert_eq!(project_for_cwd(Path::new("/nowhere/at/all"), &roots), None);
    }

    #[test]
    fn corr_stops_at_the_first_colon() {
        assert_eq!(corr_of("sup-1:2"), Some("sup-1"));
        assert_eq!(corr_of("sup-1"), Some("sup-1"));
        assert_eq!(corr_of(""), None);
    }

    #[test]
    fn requests_drop_steers_and_strip_corr() {
        let open = vec![
            record(run("r2", "working", "ship it", "2"), Some("c-1:2")),
            record(
                run(
                    "r1",
                    "queued",
                    &format!("{}\nnote", paseo::STEER_MARKER),
                    "1",
                ),
                None,
            ),
            record(run("r0", "blocked", "plain", "0"), None),
        ];
        let rows = build_requests(&open);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].corr.as_deref(), Some("c-1"));
        assert_eq!(rows[0].summary, "ship it");
        assert_eq!(rows[1].corr, None);
    }

    #[test]
    fn asks_cover_questions_permissions_and_blocked_runs_by_sent_at() {
        let questions = vec![question(7, "c-1", "\n  which db?\nmore", "3")];
        let permissions = vec![permission("rq1", "c-2", "1")];
        let open = vec![
            record(run("b1", "blocked", "wait here", "2"), Some("c-3:1")),
            record(run("b2", "blocked", "covered", "4"), Some("c-2")),
            record(run("b3", "blocked", "no request", "5"), None),
            record(run("w1", "working", "busy", "6"), Some("c-4")),
        ];
        let asks = build_asks(
            &questions,
            &permissions,
            &open,
            |corr| Some((format!("run-{corr}"), "proj".into())),
            |_| None,
        );
        let ids: Vec<&str> = asks.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["p-rq1", "b-b1", "q-7", "b-b3"]);
        assert_eq!(
            asks[0].answer_with,
            "waggledance task c-2 allow --req-id rq1"
        );
        assert_eq!(asks[0].summary, "Bash: rm -rf x");
        assert_eq!(asks[0].project_id.as_deref(), Some("proj"));
        assert_eq!(asks[1].req_id, None);
        assert_eq!(asks[1].corr, "c-3");
        assert_eq!(asks[1].answer_with, "waggledance task c-3 allow");
        assert_eq!(asks[1].summary, "leader waits on a permission: wait here");
        assert_eq!(asks[3].corr, "b3");
        assert_eq!(asks[3].run_id.as_deref(), Some("b3"));
        assert_eq!(asks[3].answer_with, "waggledance task b3 allow");
        assert_eq!(asks[3].summary, "leader waits on a permission: no request");
        assert_eq!(asks[2].summary, "which db?");
        assert_eq!(asks[2].run_id.as_deref(), Some("run-c-1"));
        assert_eq!(
            asks[2].answer_with,
            "waggledance task c-1 reply --text \"<answer>\""
        );
    }

    #[test]
    fn a_blocked_run_without_a_paseo_leader_hints_dismiss() {
        let mut herdr = run("b7", "blocked", "herdr pane", "1");
        herdr.pane_id = "wA:p3".into();
        let mut pending = run("b8", "blocked", "not started", "2");
        pending.pane_id = "paseo:pending".into();
        let open = vec![record(herdr, None), record(pending, Some("c-8"))];
        let asks = build_asks(&[], &[], &open, |_| None, |_| None);
        assert_eq!(asks[0].answer_with, "waggledance task b7 dismiss");
        assert_eq!(asks[1].answer_with, "waggledance task c-8 dismiss");
    }

    #[test]
    fn a_blocked_run_tracked_by_a_permission_row_gives_one_ask() {
        let permissions = vec![permission("rq5", "c-5", "1"), permission("rq6", "b6", "2")];
        let open = vec![
            record(run("b5", "blocked", "reply run", "3"), Some("c-5:1")),
            record(run("b6", "blocked", "bare run", "4"), None),
        ];
        let asks = build_asks(&[], &permissions, &open, |_| None, |_| None);
        let ids: Vec<&str> = asks.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["p-rq5", "p-rq6"]);
        assert_eq!(
            asks[1].answer_with,
            "waggledance task b6 allow --req-id rq6"
        );
    }

    #[test]
    fn question_summary_is_cut_to_200_chars() {
        let body = "x".repeat(300);
        let asks = build_asks(
            &[question(1, "c", &body, "1")],
            &[],
            &[],
            |_| None,
            |_| None,
        );
        assert_eq!(asks[0].summary.chars().count(), 200);
        assert_eq!(asks[0].run_id, None);
    }

    #[test]
    fn paseo_record_label_makes_a_leader() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("agents/proj");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("agent-9.json"),
            r#"{"labels":{"waggledance.role":"leader","waggledance.run":"run-5"}}"#,
        )
        .unwrap();
        let labels = record_labels(home.path(), "agent-9");
        assert_eq!(
            resolve_role(None, None, None, labels.as_ref()),
            (true, Some("run-5".to_string()))
        );
        assert_eq!(record_labels(home.path(), "agent-0"), None);
        assert_eq!(
            resolve_role(None, None, Some("run-1"), None),
            (false, Some("run-1".into()))
        );
    }

    #[test]
    fn env_role_leader_alone_makes_a_leader() {
        assert_eq!(resolve_role(Some("leader"), None, None, None), (true, None));
        assert_eq!(
            resolve_role(Some("worker"), None, None, None),
            (false, None)
        );
    }

    #[test]
    fn a_blocked_run_with_a_tracked_request_gives_one_ask() {
        let asks = build_asks(
            &[],
            &[permission("rq9", "c-5", "1")],
            &[record(run("b5", "blocked", "waiting", "2"), Some("c-5:3"))],
            |_| Some(("b5".into(), "proj".into())),
            |_| None,
        );
        let ids: Vec<&str> = asks.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["p-rq9"]);
        assert_eq!(asks[0].req_id.as_deref(), Some("rq9"));
    }

    #[test]
    fn the_board_drops_steers_from_requests_and_answered_questions_from_asks() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        let project = engine.register(&root, None).unwrap();
        let mut work = run("r-work", "working", "ship it", "2026-12-09T01:00:00Z");
        work.project_id = project.id.clone();
        engine
            .insert_run_with_request(&work, None, Some("c-7"), Some("sess"))
            .unwrap();
        let mut steer = run(
            "r-steer",
            "queued",
            &paseo::steer_task("context"),
            "2026-12-09T02:00:00Z",
        );
        steer.project_id = project.id.clone();
        engine.insert_run(&steer, None).unwrap();
        engine
            .insert_inbox_message(
                "sess",
                "c-7",
                &project.id,
                "question",
                "which db?",
                "2026-12-09T03:00:00Z",
            )
            .unwrap();

        let board = read(&engine, &root, None).unwrap();
        assert_eq!(board.project_id.as_deref(), Some(project.id.as_str()));
        let runs: Vec<&str> = board.requests.iter().map(|r| r.run_id.as_str()).collect();
        assert_eq!(runs, ["r-work"]);
        assert_eq!(board.requests[0].corr.as_deref(), Some("c-7"));
        let ids: Vec<&str> = board.asks.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids.len(), 1);
        assert!(ids[0].starts_with("q-"), "{ids:?}");
        assert_eq!(board.asks[0].run_id.as_deref(), Some("r-work"));

        assert_eq!(
            engine
                .answer_questions("c-7", "2026-12-09T04:00:00Z")
                .unwrap(),
            1
        );
        let board = read(&engine, &root, None).unwrap();
        assert!(board.asks.is_empty(), "{:?}", board.asks);
        assert_eq!(board.requests.len(), 1);
    }

    #[test]
    fn board_json_carries_exactly_the_w2_keys() {
        let board = Board {
            role: "supervisor",
            project_id: None,
            run_id: None,
            requests: build_requests(&[record(run("r1", "working", "t", "1"), Some("c-1"))]),
            asks: build_asks(
                &[question(1, "c-1", "q", "1")],
                &[],
                &[],
                |_| None,
                |_| None,
            ),
            unpromoted: None,
            unpromoted_truncated: false,
            kept: Vec::new(),
        };
        let value = serde_json::to_value(&board).unwrap();
        let keys = |v: &Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        assert_eq!(
            keys(&value),
            ["asks", "project_id", "requests", "role", "run_id"]
        );
        assert_eq!(
            keys(&value["requests"][0]),
            [
                "corr",
                "project_id",
                "run_id",
                "status",
                "summary",
                "updated_at"
            ]
        );
        assert_eq!(
            keys(&value["asks"][0]),
            [
                "answer_with",
                "corr",
                "id",
                "kind",
                "project_id",
                "req_id",
                "run_id",
                "sent_at",
                "summary"
            ]
        );
    }

    #[test]
    fn run_id_prefers_pane_then_env_then_label() {
        let labels: Map<String, Value> =
            serde_json::from_str(r#"{"waggledance.run":"lab"}"#).unwrap();
        assert_eq!(
            resolve_role(Some("leader"), Some("pane"), Some("env"), Some(&labels)),
            (true, Some("pane".into()))
        );
        assert_eq!(
            resolve_role(Some("leader"), None, Some("env"), Some(&labels)),
            (true, Some("env".into()))
        );
        assert_eq!(
            resolve_role(Some("leader"), None, None, Some(&labels)),
            (true, Some("lab".into()))
        );
    }

    #[test]
    fn only_the_waggledance_board_sees_other_projects() {
        let dir = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(dir.path()).unwrap();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        let mut ids = Vec::new();
        for name in ["waggledance", "beehive", "other"] {
            let root = base.join(name);
            std::fs::create_dir(&root).unwrap();
            let project = engine.register(&root, Some(name)).unwrap();
            let mut work = run(
                &format!("r-{name}"),
                "blocked",
                "ship it",
                "2026-12-10T01:00:00Z",
            );
            work.project_id = project.id.clone();
            let corr = format!("c-{name}");
            engine
                .insert_run_with_request(&work, None, Some(&corr), Some("sess"))
                .unwrap();
            engine
                .insert_inbox_message(
                    "sess",
                    &corr,
                    &project.id,
                    "question",
                    "which db?",
                    "2026-12-10T02:00:00Z",
                )
                .unwrap();
            ids.push(project.id);
        }
        let projects_of = |board: &Board| {
            let mut seen: Vec<String> = board
                .requests
                .iter()
                .map(|r| r.project_id.clone())
                .chain(
                    board
                        .asks
                        .iter()
                        .map(|a| a.project_id.clone().unwrap_or_default()),
                )
                .collect();
            seen.sort();
            seen.dedup();
            seen
        };

        let fleet = read(&engine, &base.join("waggledance"), None).unwrap();
        assert_eq!(fleet.project_id.as_deref(), Some("waggledance"));
        let mut all = ids.clone();
        all.sort();
        assert_eq!(projects_of(&fleet), all);

        let scoped = read(&engine, &base.join("beehive"), None).unwrap();
        assert_eq!(scoped.project_id.as_deref(), Some("beehive"));
        assert_eq!(projects_of(&scoped), ["beehive"]);
        assert_eq!(scoped.requests.len(), 1);
        assert_eq!(scoped.asks.len(), 2);

        let nowhere = tempfile::tempdir().unwrap();
        let stray = read(&engine, nowhere.path(), None).unwrap();
        assert_eq!(stray.project_id, None);
        assert!(stray.requests.is_empty(), "{:?}", stray.requests);
        assert!(stray.asks.is_empty(), "{:?}", stray.asks);
    }

    fn plain_canonical(path: &std::path::Path) -> std::path::PathBuf {
        let canonical = std::fs::canonicalize(path).unwrap();
        match canonical.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
            Some(plain) if cfg!(windows) => std::path::PathBuf::from(plain),
            _ => canonical,
        }
    }

    fn sh(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    fn repo_with_unpromoted_branch() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = plain_canonical(dir.path()).join("main");
        std::fs::create_dir(&root).unwrap();
        sh(&root, &["init", "-q", "-b", "main"]);
        sh(&root, &["commit", "-q", "--allow-empty", "-m", "base"]);
        let wt = root.parent().unwrap().join("feat");
        sh(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt/feat",
                wt.to_str().unwrap(),
            ],
        );
        sh(&wt, &["commit", "-q", "--allow-empty", "-m", "work"]);
        (dir, root)
    }

    #[test]
    fn the_supervisor_board_lists_unpromoted_worktrees_with_a_dispatch_answer() {
        let (_dir, root) = repo_with_unpromoted_branch();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        engine.register(&root, Some("demo")).unwrap();
        let trees = fleet_unpromoted(&engine, UNPROMOTED_BUDGET);
        let (list, truncated) = (trees.unpromoted, trees.truncated);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].verdict, Verdict::Unpromoted);
        assert_eq!(list[0].ahead, 1);
        let id = engine.list_projects().unwrap().remove(0).id;
        assert!(list[0].answer.starts_with(&format!(
            "waggledance dispatch --project {id} --leader --task \"merge or drop wt/feat: "
        )));
        assert!(!truncated);
        let board = Board {
            role: "supervisor",
            project_id: None,
            run_id: None,
            requests: Vec::new(),
            asks: Vec::new(),
            unpromoted: Some(list),
            unpromoted_truncated: false,
            kept: Vec::new(),
        };
        assert!(plain(&board).contains("Unpromoted worktrees (1)"));
        let value = serde_json::to_value(&board).unwrap();
        assert_eq!(value["unpromoted"][0]["verdict"], "unpromoted");
        assert!(value.get("unpromoted_truncated").is_none());
    }

    #[test]
    fn an_elapsed_budget_stops_the_probe_and_flags_truncation() {
        let (_dir, root) = repo_with_unpromoted_branch();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        engine.register(&root, Some("demo")).unwrap();
        assert_eq!(
            fleet_unpromoted(&engine, Duration::ZERO),
            FleetTrees {
                truncated: true,
                ..FleetTrees::default()
            }
        );
    }

    #[test]
    fn a_project_whose_git_probe_fails_is_skipped_on_the_board() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        engine.register(dir.path(), Some("plain")).unwrap();
        assert_eq!(
            fleet_unpromoted(&engine, Duration::from_secs(5)),
            FleetTrees::default()
        );
    }

    #[test]
    fn a_live_working_run_for_the_feature_makes_the_worktree_in_flight() {
        let (_dir, root) = repo_with_unpromoted_branch();
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        engine.register(&root, Some("demo")).unwrap();
        let mut held = run("r-live", "working", "t", "1");
        held.project_id = "demo".into();
        engine.insert_run(&held, Some("feat")).unwrap();
        let rows = worktree_rows(&engine, "demo", &root).unwrap();
        assert_eq!(rows[0].verdict, Verdict::InFlight);
        assert_eq!(rows[0].runs[0].id, "r-live");
    }
}

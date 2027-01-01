//! SQLite adapter: project registry, runs, inbox, tasks and holds.
//! Behind a `Mutex<Connection>` so it is Send+Sync for the async daemon.

use crate::domain::{
    DeliveryState, Goal, GoalArtifact, GoalTask, InboxMessage, LeaderHold, LeaderRun,
    LeaderRuntime, PermissionRequest, Project, ReplyDelivery, ReplyEvent, ReplyKind, RouteId, Run,
    RunAcceptance, RunDependency, RunExpectation, RunRecord, RunResultRow, TaskOrigin,
    UnansweredQuestion, UpkeepDispatch, UpkeepTick, WdTask,
};
use crate::error::Result;
use crate::intake::{IntakeItem, IntakeVerdict};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub struct SqliteStore {
    conn: Mutex<Connection>,
}

pub const MAX_RUN_ATTEMPTS: i64 = 3;

const TERMINAL_STATUSES: &str = "('done','lost','dismissed','timeout')";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusWrite {
    Applied,
    Refused { current: String },
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTransition {
    pub from_status: Option<String>,
    pub to_status: String,
    pub at: String,
    pub actor: String,
    pub applied: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportRun {
    pub id: String,
    pub project_id: String,
    pub status: String,
    pub updated_at: String,
    pub last_signal_at: Option<String>,
    pub attempts: i64,
    pub follow_up_of: Option<String>,
    pub verification: Option<String>,
    pub provider: Option<String>,
    pub fallback_reason: Option<String>,
    pub cost: Option<f64>,
    pub sent: bool,
    pub transitions: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NightlyReview {
    pub event_id: String,
    pub created_at: String,
    pub report_json: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requeue {
    Queued,
    Capped,
    NotWorking,
}

fn nightly_review_row(r: &rusqlite::Row) -> rusqlite::Result<NightlyReview> {
    Ok(NightlyReview {
        event_id: r.get(0)?,
        created_at: r.get(1)?,
        report_json: r.get(2)?,
    })
}

impl SqliteStore {
    /// Open (creating if needed) the registry DB and run migrations.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::from_conn(conn)
    }

    /// In-memory store (tests).
    pub fn open_in_memory() -> Result<Self> {
        Self::from_conn(Connection::open_in_memory()?)
    }

    fn from_conn(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        // The MCP process and the daemon both open registry.db; WAL is on but
        // without a busy_timeout a writer racing the watcher's reindex hits
        // SQLITE_BUSY immediately instead of waiting (plan.md Approach 7).
        conn.pragma_update(None, "busy_timeout", 5000).ok();
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // ---- projects ----

    pub fn upsert_project(&self, p: &Project) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO projects(id,name,root_path,created_at,last_seen_at,orchestration_enabled)
             VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET name=?2, root_path=?3, last_seen_at=?5",
            params![
                p.id,
                p.name,
                p.root_path.to_string_lossy(),
                p.created_at,
                p.last_seen_at,
                p.orchestration_enabled
            ],
        )?;
        Ok(())
    }

    pub fn get_project(&self, id: &str) -> Result<Option<Project>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,name,root_path,created_at,last_seen_at,orchestration_enabled FROM projects WHERE id=?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows.next()?.map(row_to_project))
    }

    pub fn find_project_by_root(&self, root: &Path) -> Result<Option<Project>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,name,root_path,created_at,last_seen_at,orchestration_enabled FROM projects WHERE root_path=?1",
        )?;
        let mut rows = stmt.query(params![root.to_string_lossy()])?;
        Ok(rows.next()?.map(row_to_project))
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT id,name,root_path,created_at,last_seen_at,orchestration_enabled FROM projects ORDER BY last_seen_at DESC")?;
        let rows = stmt.query_map([], |r| Ok(row_to_project(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "DELETE FROM reply_deliveries WHERE event_id IN (SELECT event_id FROM reply_events WHERE project_id=?1)",
            params![id],
        )?;
        c.execute("DELETE FROM reply_events WHERE project_id=?1", params![id])?;
        c.execute("DELETE FROM runs WHERE project_id=?1", params![id])?;
        c.execute("DELETE FROM inbox WHERE project_id=?1", params![id])?;
        c.execute(
            "DELETE FROM permission_requests
             WHERE corr IN (SELECT corr FROM tasks WHERE project_id=?1)",
            params![id],
        )?;
        c.execute("DELETE FROM tasks WHERE project_id=?1", params![id])?;
        c.execute("DELETE FROM projects WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn set_orchestration_enabled(&self, project_id: &str, enabled: bool) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE projects SET orchestration_enabled=?2 WHERE id=?1",
            params![project_id, enabled],
        )?;
        Ok(())
    }

    // ---- runs (D7) ----

    /// Persist one run. `feature` is the bee feature the run was started
    /// for (board-run-actions D3) — `None` for every run that is not a
    /// board-triggered one (the MCP dispatch tool's own runs), which is
    /// also what every row written before the `feature` column existed
    /// reads back as.
    ///
    /// It is a separate argument rather than a `Run` field because
    /// [`Run`] is constructed by literal in several places this cell may
    /// not touch; see `Run`'s own doc for the note.
    pub fn insert_run(&self, r: &Run, feature: Option<&str>) -> Result<()> {
        self.insert_run_with_request(r, feature, None, None)
            .map(|_| ())
    }

    pub fn insert_run_with_request(
        &self,
        r: &Run,
        feature: Option<&str>,
        request_id: Option<&str>,
        caller: Option<&str>,
    ) -> Result<String> {
        self.insert_follow_up_run(r, feature, request_id, caller, None, false)
    }

    pub fn insert_follow_up_run(
        &self,
        r: &Run,
        feature: Option<&str>,
        request_id: Option<&str>,
        caller: Option<&str>,
        follow_up_of: Option<&str>,
        handoff: bool,
    ) -> Result<String> {
        self.insert_leader_run(
            r,
            feature,
            request_id,
            caller,
            follow_up_of,
            handoff,
            &LeaderRuntime::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_leader_run(
        &self,
        r: &Run,
        feature: Option<&str>,
        request_id: Option<&str>,
        caller: Option<&str>,
        follow_up_of: Option<&str>,
        handoff: bool,
        runtime: &LeaderRuntime,
    ) -> Result<String> {
        self.insert_leader_run_after(
            r,
            feature,
            request_id,
            caller,
            follow_up_of,
            handoff,
            runtime,
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert_leader_run_after(
        &self,
        r: &Run,
        feature: Option<&str>,
        request_id: Option<&str>,
        caller: Option<&str>,
        follow_up_of: Option<&str>,
        handoff: bool,
        runtime: &LeaderRuntime,
        depends_on: &[String],
    ) -> Result<String> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let inserted = tx.execute(
            "INSERT INTO runs(id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at,feature,request_id,caller,follow_up_of,handoff,leader_provider,leader_mode,leader_thinking)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
             ON CONFLICT(project_id,request_id) WHERE request_id IS NOT NULL DO NOTHING",
            params![
                r.id,
                r.project_id,
                r.pane_id,
                r.preset_label,
                r.task,
                r.baseline,
                r.marker,
                r.status,
                r.created_at,
                r.updated_at,
                feature,
                request_id,
                caller,
                follow_up_of,
                handoff,
                runtime.provider,
                runtime.mode,
                runtime.thinking
            ],
        )?;
        if inserted == 1 {
            for dep in depends_on {
                tx.execute(
                    "INSERT OR IGNORE INTO run_deps(run_id, depends_on) VALUES(?1,?2)",
                    params![r.id, dep],
                )?;
            }
            tx.commit()?;
            return Ok(r.id.clone());
        }
        Ok(tx.query_row(
            "SELECT id FROM runs WHERE project_id=?1 AND request_id=?2",
            params![r.project_id, request_id],
            |row| row.get(0),
        )?)
    }

    pub fn run_dependencies(&self, run_id: &str) -> Result<Vec<RunDependency>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT d.depends_on, r.status,
                    (SELECT verification FROM run_results WHERE run_id=d.depends_on AND stale=0 ORDER BY id DESC LIMIT 1),
                    NOT EXISTS (
                        SELECT 1 FROM inbox q
                        WHERE q.kind='question' AND q.answered_at IS NULL
                          AND (q.project_id IS NULL OR q.project_id=r.project_id)
                          AND q.corr NOT IN (SELECT corr FROM tasks WHERE state='closed')
                          AND (q.corr=r.id OR q.corr=r.request_id
                               OR substr(r.request_id,1,length(q.corr)+1)=q.corr||':')
                    )
                    AND COALESCE((
                        SELECT f.status FROM runs f
                        WHERE f.project_id=r.project_id AND f.id<>d.run_id
                          AND (f.id=r.id
                               OR substr(f.request_id,1,length(r.id)+1)=r.id||':'
                               OR substr(f.request_id,1,length(r.request_id)+1)=r.request_id||':')
                        ORDER BY f.created_at DESC, f.rowid DESC LIMIT 1
                    ),'')='done'
             FROM run_deps d LEFT JOIN runs r ON r.id=d.depends_on
             WHERE d.run_id=?1 ORDER BY d.rowid",
        )?;
        let rows = stmt.query_map(params![run_id], |row| {
            Ok(RunDependency {
                run_id: row.get(0)?,
                status: row.get(1)?,
                verification: row.get(2)?,
                settled: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn run_by_request(&self, project_id: &str, request_id: &str) -> Result<Option<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE project_id=?1 AND request_id=?2",
        )?;
        let mut rows = stmt.query(params![project_id, request_id])?;
        Ok(rows.next()?.map(row_to_run))
    }

    pub fn run_follow_up_of(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT follow_up_of FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    pub fn run_is_handoff(&self, id: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT handoff FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, i64>(0).ok())
            .is_some_and(|h| h != 0))
    }

    pub fn run_leader_runtime(&self, id: &str) -> Result<LeaderRuntime> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT leader_provider, leader_mode, leader_thinking FROM runs WHERE id=?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(r) => Ok(LeaderRuntime {
                provider: r.get(0)?,
                mode: r.get(1)?,
                thinking: r.get(2)?,
            }),
            None => Ok(LeaderRuntime::default()),
        }
    }

    pub fn set_run_modes(&self, id: &str, requested: &str, effective: Option<&str>) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE runs SET leader_mode_requested=?2, leader_mode_effective=?3 WHERE id=?1",
            params![id, requested, effective],
        )?;
        Ok(())
    }

    pub fn set_run_route(
        &self,
        id: &str,
        provider: &str,
        fallback_reason: Option<&str>,
    ) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE runs SET provider=?2, fallback_reason=?3 WHERE id=?1",
            params![id, provider, fallback_reason],
        )?;
        Ok(())
    }

    pub fn run_route(&self, id: &str) -> Result<(Option<String>, Option<String>)> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT provider, fallback_reason FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(r) => Ok((r.get(0)?, r.get(1)?)),
            None => Ok((None, None)),
        }
    }

    pub fn run_modes(&self, id: &str) -> Result<(Option<String>, Option<String>)> {
        let c = self.conn.lock().unwrap();
        let mut stmt =
            c.prepare("SELECT leader_mode_requested, leader_mode_effective FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        match rows.next()? {
            Some(r) => Ok((r.get(0)?, r.get(1)?)),
            None => Ok((None, None)),
        }
    }

    pub fn set_run_continuation(&self, id: &str, continuation: &str, reason: &str) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "UPDATE runs SET continuation=?2, continuation_reason=?3 WHERE id=?1",
            params![id, continuation, reason],
        )?;
        Ok(())
    }

    pub fn run_continuation(&self, id: &str) -> Result<Option<(String, String)>> {
        let c = self.conn.lock().unwrap();
        let found = c
            .query_row(
                "SELECT continuation, continuation_reason FROM runs WHERE id=?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                    ))
                },
            )
            .optional()?;
        Ok(found.and_then(|(kind, reason)| Some((kind?, reason.unwrap_or_default()))))
    }

    pub fn runs_on_pane(&self, pane_id: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE pane_id=?1 ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![pane_id], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn family_handoffs(&self, root: &str) -> Result<HashSet<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "WITH RECURSIVE fam(id) AS (
                SELECT ?1
                UNION
                SELECT r.id FROM runs r JOIN fam ON r.follow_up_of=fam.id
             )
             SELECT id FROM runs WHERE handoff=1 AND id IN (SELECT id FROM fam)",
        )?;
        let rows = stmt.query_map(params![root], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn run_request_id(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT request_id FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    pub fn follow_up_chain(&self, id: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "WITH RECURSIVE up(id, parent, depth) AS (
                SELECT id, follow_up_of, 0 FROM runs WHERE id=?1
                UNION ALL
                SELECT r.id, r.follow_up_of, up.depth+1 FROM runs r JOIN up ON r.id=up.parent
                WHERE up.depth < 64
             )
             SELECT r.id,r.project_id,r.pane_id,r.preset_label,r.task,r.baseline,r.marker,r.status,r.created_at,r.updated_at
             FROM up JOIN runs r ON r.id=up.id ORDER BY up.depth DESC",
        )?;
        let rows = stmt.query_map(params![id], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn follow_up_family(&self, root: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "WITH RECURSIVE fam(id) AS (
                SELECT ?1
                UNION
                SELECT r.id FROM runs r JOIN fam ON r.follow_up_of=fam.id
             )
             SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE id IN (SELECT id FROM fam) ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![root], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn leader_runs(
        &self,
        project_id: &str,
        pane_id: &str,
        limit: usize,
    ) -> Result<Vec<LeaderRun>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at,request_id,follow_up_of
             FROM runs WHERE project_id=?1 AND pane_id=?2
             ORDER BY created_at DESC, rowid DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![project_id, pane_id, limit as i64], |r| {
            Ok(LeaderRun {
                run: row_to_run(r),
                request_id: r.get(10)?,
                follow_up_of: r.get(11)?,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    fn select_run_records(
        &self,
        filter: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<RunRecord>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(&format!(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at,request_id,caller,follow_up_of
             FROM runs {filter}"
        ))?;
        let rows = stmt.query_map(args, |r| {
            Ok(RunRecord {
                run: row_to_run(r),
                request_id: r.get(10)?,
                caller: r.get(11)?,
                follow_up_of: r.get(12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_open_runs(&self) -> Result<Vec<RunRecord>> {
        self.select_run_records(
            "WHERE status IN ('queued','working','blocked') ORDER BY created_at DESC, rowid DESC",
            params![],
        )
    }

    pub fn runs_for_corr(&self, corr: &str) -> Result<Vec<RunRecord>> {
        self.select_run_records(
            "WHERE id=?1 OR request_id=?1 OR substr(request_id,1,length(?1)+1)=?1||':'
             ORDER BY created_at DESC, rowid DESC",
            params![corr],
        )
    }

    pub fn result_mail_since(&self, corr: &str, since: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT created_at FROM inbox WHERE corr=?1 AND kind='result' AND julianday(created_at)>=julianday(?2)",
        )?;
        let candidates = stmt
            .query_map(params![corr, since], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let Ok(since_at) = OffsetDateTime::parse(since, &Rfc3339) else {
            return Ok(!candidates.is_empty());
        };
        Ok(candidates.iter().any(|at| {
            OffsetDateTime::parse(at, &Rfc3339).map_or(true, |mail_at| mail_at >= since_at)
        }))
    }

    pub fn unanswered_questions(&self) -> Result<Vec<UnansweredQuestion>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT seq, corr, project_id, body, created_at FROM inbox
             WHERE kind='question' AND answered_at IS NULL
               AND corr NOT IN (SELECT corr FROM tasks WHERE state='closed')
             ORDER BY created_at ASC, seq ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UnansweredQuestion {
                seq: r.get(0)?,
                corr: r.get(1)?,
                project_id: r.get(2)?,
                body: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn open_question_on_pane(&self, pane_id: &str) -> Result<Option<UnansweredQuestion>> {
        for q in self.unanswered_questions()? {
            let family = self.runs_for_corr(&q.corr)?;
            if family.first().is_some_and(|r| r.run.pane_id == pane_id) {
                return Ok(Some(q));
            }
        }
        Ok(None)
    }

    pub fn answer_questions(&self, corr: &str, at: &str) -> Result<usize> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE inbox SET answered_at=?2
             WHERE corr=?1 AND kind='question' AND answered_at IS NULL",
            params![corr, at],
        )?)
    }

    pub fn project_for_corr(&self, corr: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT project_id FROM runs
             WHERE request_id=?1 OR substr(request_id,1,length(?1)+1)=?1||':'
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![corr])?;
        Ok(rows.next()?.map(|r| r.get(0)).transpose()?)
    }

    pub fn run_caller(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT caller FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    pub fn run_attempts(&self, id: &str) -> Result<Option<i64>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT attempts FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows.next()?.and_then(|r| r.get::<_, i64>(0).ok()))
    }

    pub fn set_run_expectation(&self, id: &str, exp: &RunExpectation) -> Result<()> {
        let criteria = exp
            .criteria
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| crate::error::Error::Other(e.to_string()))?;
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET expected_revision=?2, criteria=?3 WHERE id=?1",
            params![id, exp.expected_revision, criteria],
        )?;
        Ok(())
    }

    pub fn run_expectation(&self, id: &str) -> Result<RunExpectation> {
        let c = self.conn.lock().unwrap();
        let row: Option<(Option<String>, Option<String>)> = c
            .query_row(
                "SELECT expected_revision, criteria FROM runs WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (expected_revision, criteria) = row.unwrap_or((None, None));
        Ok(RunExpectation {
            expected_revision,
            criteria: criteria.and_then(|raw| serde_json::from_str(&raw).ok()),
        })
    }

    pub fn insert_run_result(&self, row: &RunResultRow) -> Result<bool> {
        Ok(self.insert_legacy_result(row)? != VerdictStored::Duplicate)
    }

    pub fn insert_legacy_result(&self, row: &RunResultRow) -> Result<VerdictStored> {
        let c = self.conn.lock().unwrap();
        let has_verdict: i64 = c.query_row(
            "SELECT count(*) FROM run_results
             WHERE project_id=?1 AND request_id IS ?2 AND generated_at IS NOT NULL",
            params![row.project_id, row.request_id],
            |r| r.get(0),
        )?;
        let n = c.execute(
            "INSERT OR IGNORE INTO run_results
             (run_id, request_id, project_id, schema, digest, raw, verification, reasons, bee_claim, received_at, late, stale)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                row.run_id,
                row.request_id,
                row.project_id,
                row.schema,
                row.digest,
                row.raw,
                row.verification,
                row.reasons,
                row.bee_claim,
                row.received_at,
                row.late,
                has_verdict > 0
            ],
        )?;
        Ok(match (n, has_verdict > 0) {
            (0, _) => VerdictStored::Duplicate,
            (_, true) => VerdictStored::Stale,
            _ => VerdictStored::New,
        })
    }

    pub fn set_run_request_body(&self, id: &str, request_json: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET request=?2 WHERE id=?1",
            params![id, request_json],
        )?;
        Ok(())
    }

    pub fn run_request_body(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        Ok(
            c.query_row("SELECT request FROM runs WHERE id=?1", params![id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?
            .flatten(),
        )
    }

    pub fn insert_verdict_result(
        &self,
        row: &RunResultRow,
        event_id: &str,
        generated_at: &str,
        claimed_stale: bool,
    ) -> Result<VerdictStored> {
        let c = self.conn.lock().unwrap();
        let seen: i64 = c.query_row(
            "SELECT count(*) FROM run_results
             WHERE project_id=?1 AND request_id IS ?2 AND event_id=?3",
            params![row.project_id, row.request_id, event_id],
            |r| r.get(0),
        )?;
        if seen > 0 {
            return Ok(VerdictStored::Duplicate);
        }
        let newest: Option<String> = c
            .query_row(
                "SELECT generated_at FROM run_results
                 WHERE project_id=?1 AND request_id IS ?2 AND stale=0 AND generated_at IS NOT NULL
                 ORDER BY id DESC LIMIT 1",
                params![row.project_id, row.request_id],
                |r| r.get(0),
            )
            .optional()?;
        let unparseable = OffsetDateTime::parse(generated_at, &Rfc3339).is_err();
        let from_the_future = is_past_receipt(generated_at, &row.received_at, FUTURE_SKEW_SECS);
        let stale = claimed_stale
            || unparseable
            || from_the_future
            || newest.is_some_and(|newest| is_older(generated_at, &newest));
        let n = c.execute(
            "INSERT OR IGNORE INTO run_results
             (run_id, request_id, project_id, schema, digest, raw, verification, reasons, bee_claim, received_at, late, event_id, generated_at, stale)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![
                row.run_id,
                row.request_id,
                row.project_id,
                row.schema,
                row.digest,
                row.raw,
                row.verification,
                row.reasons,
                row.bee_claim,
                row.received_at,
                row.late,
                event_id,
                generated_at,
                stale
            ],
        )?;
        Ok(match (n, stale) {
            (0, _) => VerdictStored::Duplicate,
            (_, true) => VerdictStored::Stale,
            _ => VerdictStored::New,
        })
    }

    pub fn count_run_results(&self, run_id: &str) -> Result<i64> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT count(*) FROM run_results WHERE run_id=?1",
            params![run_id],
            |r| r.get(0),
        )?)
    }

    pub fn count_stale_run_results(&self, run_id: &str) -> Result<i64> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT count(*) FROM run_results WHERE run_id=?1 AND stale=1",
            params![run_id],
            |r| r.get(0),
        )?)
    }

    pub fn latest_run_result(&self, run_id: &str) -> Result<Option<RunResultRow>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT run_id, request_id, project_id, schema, digest, raw, verification, reasons, bee_claim, received_at, late
             FROM run_results WHERE run_id=?1 AND stale=0 ORDER BY id DESC LIMIT 1",
            params![run_id],
            |r| {
                Ok(RunResultRow {
                    run_id: r.get(0)?,
                    request_id: r.get(1)?,
                    project_id: r.get(2)?,
                    schema: r.get(3)?,
                    digest: r.get(4)?,
                    raw: r.get(5)?,
                    verification: r.get(6)?,
                    reasons: r.get(7)?,
                    bee_claim: r.get(8)?,
                    received_at: r.get(9)?,
                    late: r.get(10)?,
                })
            },
        )
        .optional()?)
    }

    pub fn create_goal(
        &self,
        id: &str,
        title: &str,
        created_at: &str,
        tasks: &[(String, String)],
        required_artifacts: &[String],
    ) -> Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO goals(id, title, created_at) VALUES(?1,?2,?3)",
            params![id, title, created_at],
        )?;
        for (project_id, task_id) in tasks {
            tx.execute(
                "INSERT OR IGNORE INTO goal_tasks(goal_id, project_id, task_id, required) VALUES(?1,?2,?3,1)",
                params![id, project_id, task_id],
            )?;
        }
        for kind in required_artifacts {
            tx.execute(
                "INSERT OR IGNORE INTO goal_requirements(goal_id, artifact_kind) VALUES(?1,?2)",
                params![id, kind],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn require_goal(c: &Connection, id: &str) -> Result<()> {
        let found: i64 =
            c.query_row("SELECT count(*) FROM goals WHERE id=?1", params![id], |r| {
                r.get(0)
            })?;
        if found == 0 {
            return Err(crate::error::Error::Other(format!("no such goal: {id}")));
        }
        Ok(())
    }

    pub fn attach_goal_task(
        &self,
        goal_id: &str,
        project_id: &str,
        task_id: &str,
        run_id: &str,
    ) -> Result<()> {
        let c = self.conn.lock().unwrap();
        Self::require_goal(&c, goal_id)?;
        c.execute(
            "INSERT INTO goal_tasks(goal_id, project_id, task_id, run_id, required) VALUES(?1,?2,?3,?4,1)
             ON CONFLICT(goal_id, project_id, task_id) DO UPDATE SET run_id=?4",
            params![goal_id, project_id, task_id, run_id],
        )?;
        Ok(())
    }

    pub fn record_goal_artifact(&self, goal_id: &str, artifact: &GoalArtifact) -> Result<()> {
        let c = self.conn.lock().unwrap();
        Self::require_goal(&c, goal_id)?;
        c.execute(
            "INSERT INTO goal_artifacts(goal_id, kind, subject, project_id, ref, recorded_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(goal_id, kind, subject) DO UPDATE SET project_id=?4, ref=?5",
            params![
                goal_id,
                artifact.kind,
                artifact.subject,
                artifact.project_id,
                artifact.reference,
                artifact.recorded_at
            ],
        )?;
        Ok(())
    }

    pub fn count_goal_rows(&self, table: &str) -> Result<i64> {
        let known = ["goals", "goal_tasks", "goal_artifacts", "goal_requirements"];
        if !known.contains(&table) {
            return Err(crate::error::Error::Other(format!(
                "not a goal table: {table}"
            )));
        }
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
    }

    pub fn get_goal(&self, id: &str) -> Result<Option<Goal>> {
        let c = self.conn.lock().unwrap();
        let head = c
            .query_row(
                "SELECT title, created_at FROM goals WHERE id=?1",
                params![id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((title, created_at)) = head else {
            return Ok(None);
        };
        let tasks = c
            .prepare(
                "SELECT project_id, task_id, run_id, required FROM goal_tasks WHERE goal_id=?1 ORDER BY project_id, task_id",
            )?
            .query_map(params![id], |r| {
                Ok(GoalTask {
                    project_id: r.get(0)?,
                    task_id: r.get(1)?,
                    run_id: r.get(2)?,
                    required: r.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let required_artifacts = c
            .prepare("SELECT artifact_kind FROM goal_requirements WHERE goal_id=?1 ORDER BY artifact_kind")?
            .query_map(params![id], |r| r.get(0))?
            .collect::<std::result::Result<Vec<String>, _>>()?;
        let artifacts = c
            .prepare(
                "SELECT kind, subject, project_id, ref, recorded_at FROM goal_artifacts WHERE goal_id=?1 ORDER BY subject, kind",
            )?
            .query_map(params![id], |r| {
                Ok(GoalArtifact {
                    kind: r.get(0)?,
                    subject: r.get(1)?,
                    project_id: r.get(2)?,
                    reference: r.get(3)?,
                    recorded_at: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Some(Goal {
            id: id.to_string(),
            title,
            created_at,
            tasks,
            required_artifacts,
            artifacts,
        }))
    }

    pub fn set_run_acceptance(&self, row: &RunAcceptance) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO run_acceptance (run_id, state, actor, at, note) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(run_id) DO UPDATE SET state=?2, actor=?3, at=?4, note=?5",
            params![row.run_id, row.state, row.actor, row.at, row.note],
        )?;
        Ok(())
    }

    pub fn run_acceptance(&self, run_id: &str) -> Result<Option<RunAcceptance>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT run_id, state, actor, at, note FROM run_acceptance WHERE run_id=?1",
            params![run_id],
            |r| {
                Ok(RunAcceptance {
                    run_id: r.get(0)?,
                    state: r.get(1)?,
                    actor: r.get(2)?,
                    at: r.get(3)?,
                    note: r.get(4)?,
                })
            },
        )
        .optional()?)
    }

    pub fn list_queued_paseo_runs(&self, project_id: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE project_id=?1 AND status='queued' AND pane_id LIKE 'paseo:%'
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![project_id], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn list_projects_with_queued_paseo_runs(&self) -> Result<Vec<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT DISTINCT project_id FROM runs
             WHERE status='queued' AND pane_id LIKE 'paseo:%' ORDER BY project_id",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn active_run_rows(&self) -> Result<Vec<(String, bool, u32)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT project_id, COALESCE(request_id,'') LIKE 'upkeep-%', COUNT(*) FROM runs
             WHERE status IN ('working','blocked') AND pane_id LIKE 'paseo:%'
               AND NOT (status='blocked' AND pane_id='paseo:pending')
             GROUP BY project_id, 2",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? == 1,
                r.get::<_, u32>(2)?,
            ))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn claim_queued_run(&self, id: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let changed = c.execute(
            "UPDATE runs SET status='working', delivery_phase='claimed'
             WHERE id=?1 AND status='queued'",
            params![id],
        )?;
        Ok(changed == 1)
    }

    pub fn unclaim_run(&self, id: &str, at: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let changed = c.execute(
            "UPDATE runs SET status='queued', updated_at=?2, last_signal_at=?2
             WHERE id=?1 AND status='working' AND delivery_phase='claimed'",
            params![id, at],
        )?;
        Ok(changed == 1)
    }

    pub fn mark_run_sending(&self, id: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET delivery_phase='sending' WHERE id=?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn run_claimed_unsent(&self, id: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT COALESCE(delivery_phase,'')='claimed' FROM runs WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false))
    }

    pub fn list_claimed_unsent_runs(&self) -> Result<Vec<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id FROM runs
             WHERE status='working' AND pane_id='paseo:pending' AND delivery_phase='claimed'",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn later_sent_runs(&self, id: &str) -> Result<Vec<RunRecord>> {
        self.select_run_records(
            "WHERE project_id=(SELECT project_id FROM runs WHERE id=?1)
               AND rowid>(SELECT rowid FROM runs WHERE id=?1)
               AND status IN ('working','blocked','done')
               AND pane_id LIKE 'paseo:%' AND pane_id<>'paseo:pending'
             ORDER BY rowid",
            params![id],
        )
    }

    pub fn latest_result_mail(&self, corr: &str, since: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT body FROM inbox
             WHERE corr=?1 AND kind='result' AND julianday(created_at)>=julianday(?2)
             ORDER BY seq DESC LIMIT 1",
            params![corr, since],
            |r| r.get(0),
        )
        .optional()?)
    }

    pub fn set_run_request(&self, id: &str, request_id: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET request_id=?2 WHERE id=?1",
            params![id, request_id],
        )?;
        Ok(())
    }

    pub fn set_run_session(&self, id: &str, session_id: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let changed = c.execute(
            "UPDATE runs SET session_id=?2 WHERE id=?1 AND session_id IS NULL",
            params![id, session_id],
        )?;
        Ok(changed == 1)
    }

    pub fn run_session(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let found = c
            .query_row(
                "SELECT session_id FROM runs WHERE id=?1",
                params![id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(found.flatten())
    }

    pub fn run_sessions(&self) -> Result<HashMap<String, crate::usage_rows::RunMeta>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT session_id, preset_label, task FROM runs
             WHERE session_id IS NOT NULL ORDER BY created_at",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                crate::usage_rows::RunMeta {
                    preset_label: row.get(1)?,
                    task: row.get(2)?,
                },
            ))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn set_run_pane(&self, id: &str, pane_id: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET pane_id=?2 WHERE id=?1",
            params![id, pane_id],
        )?;
        Ok(())
    }

    pub fn requeue_run(&self, id: &str) -> Result<Requeue> {
        let c = self.conn.lock().unwrap();
        let attempts: Option<i64> = c
            .query_row(
                "SELECT attempts FROM runs WHERE id=?1 AND status='working'",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        match attempts {
            None => Ok(Requeue::NotWorking),
            Some(n) if n >= MAX_RUN_ATTEMPTS => Ok(Requeue::Capped),
            Some(_) => {
                c.execute(
                    "UPDATE runs SET status='queued', attempts=attempts+1 WHERE id=?1 AND status='working'",
                    params![id],
                )?;
                Ok(Requeue::Queued)
            }
        }
    }

    pub fn list_inflight_paseo_runs(&self) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE status IN ('working','blocked') AND pane_id LIKE 'paseo:%'
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn list_leader_waits(&self, lost_since: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs
             WHERE pane_id LIKE 'paseo:%'
               AND (status='blocked' OR (status='lost' AND updated_at >= ?1))
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map(params![lost_since], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_run_status(
        &self,
        id: &str,
        status: &str,
        updated_at: &str,
        baseline: Option<&str>,
        marker: Option<&str>,
        actor: &str,
        reason: Option<&str>,
    ) -> Result<StatusWrite> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let from = current_status(&tx, id)?;
        let changed = tx.execute(
            &format!(
                "UPDATE runs SET status=?2, updated_at=?3, last_signal_at=?3,
                   baseline=COALESCE(?4, baseline),
                   marker=COALESCE(?5, marker)
                 WHERE id=?1 AND (status NOT IN {TERMINAL_STATUSES} OR status=?2)"
            ),
            params![id, status, updated_at, baseline, marker],
        )?;
        record_transition(
            &tx,
            id,
            from.as_deref(),
            status,
            updated_at,
            actor,
            changed == 1,
            reason,
        )?;
        tx.commit()?;
        Ok(write_outcome(changed, from))
    }

    pub fn touch_run_signal(&self, id: &str, at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET last_signal_at=?2
             WHERE id=?1 OR request_id=?1 OR substr(request_id,1,length(?1)+1)=?1||':'",
            params![id, at],
        )?;
        Ok(())
    }

    pub fn run_last_signal(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT last_signal_at FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(match rows.next()? {
            Some(row) => row.get(0)?,
            None => None,
        })
    }

    pub fn get_run(&self, id: &str) -> Result<Option<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE id=?1",
        )?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows.next()?.map(row_to_run))
    }

    pub fn list_runs(&self, project_id: &str, limit: usize) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE project_id=?1 ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![project_id, limit as i64], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Every run this project started for `feature` that is still `working`
    /// (board-run-actions D3, the per-feature run lock). Newest first.
    ///
    /// Deliberately only the `working` rows: a run that reached any terminal
    /// status has released the feature, and a run whose pane has since
    /// vanished is filtered out by the caller against a live herdr snapshot
    /// — this store cannot know that, so it never guesses. Rows written
    /// before the `feature` column existed carry SQL NULL and match no
    /// feature at all, which is the right answer: they were never board
    /// runs.
    pub fn list_live_runs_for_feature(&self, project_id: &str, feature: &str) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE project_id=?1 AND feature=?2 AND status='working'
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![project_id, feature], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Every still-`working` run waggledance itself spawned, across all
    /// projects — the reaper's sweep list (board-run-reaper D1,
    /// `eecfefeb`). Newest first.
    ///
    /// Two filters, both load-bearing:
    ///
    /// - `status='working'`: a run that already reached any terminal status
    ///   (`done`, `blocked`, `timeout`, `lost`) is finished business, and
    ///   re-awaiting it would re-read a pane that may belong to someone
    ///   else by now.
    /// - `preset_label IS NOT NULL`: waggledance spawned this pane. A
    ///   `DispatchTarget::Pane` run borrows a pane the user already owned
    ///   and leaves the column NULL exactly there — the same guard
    ///   `orchestrate::finish` reads before closing anything — so the
    ///   reaper never so much as looks at a human's own pane.
    ///
    /// Deliberately project-blind, unlike
    /// [`list_live_runs_for_feature`](Self::list_live_runs_for_feature):
    /// the leak D1 names is who-calls-await, not which project or which
    /// button dispatched, so the sweep covers board runs and abandoned MCP
    /// dispatches alike. Age is not filtered here — the caller's grace
    /// window is a policy the store has no business holding.
    pub fn list_unattended_working_runs(&self) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE status='working' AND preset_label IS NOT NULL
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn list_working_paseo_runs(&self) -> Result<Vec<Run>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id,project_id,pane_id,preset_label,task,baseline,marker,status,created_at,updated_at
             FROM runs WHERE status='working' AND pane_id LIKE 'paseo:%'
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok(row_to_run(r)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// The `feature` column of one run row, for the round-trip proof and for
    /// any caller that holds a [`Run`] and needs the column the struct does
    /// not carry. `Ok(None)` for both an unknown id and a NULL column.
    pub fn run_feature(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT feature FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    /// Record the transcript delta a run ended with.
    ///
    /// Written only once a run reaches a terminal status, so a non-NULL
    /// column means "this run is over, and this is what it left on screen"
    /// — which is what lets a second await answer from the ledger instead
    /// of re-reading a pane that may already have been closed.
    ///
    /// Column-only, like `feature`, and for the same reason: see [`Run`]'s
    /// own doc on why neither becomes a struct field.
    pub fn set_run_final_transcript(&self, id: &str, transcript: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET final_transcript=?2 WHERE id=?1",
            params![id, transcript],
        )?;
        Ok(())
    }

    /// The `final_transcript` column of one run row. `Ok(None)` for an
    /// unknown id, for a run that has not finished, and for every row
    /// written before the column existed — all three are honestly "no
    /// stored transcript", and the caller treats them alike.
    pub fn run_final_transcript(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT final_transcript FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_run(
        &self,
        id: &str,
        status: &str,
        updated_at: &str,
        transcript: Option<&str>,
        notice: Option<(&str, &str)>,
        actor: &str,
        reason: Option<&str>,
    ) -> Result<StatusWrite> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let from = current_status(&tx, id)?;
        let changed = tx.execute(
            &format!(
                "UPDATE runs SET status=?2, updated_at=?3, last_signal_at=?3,
                   final_transcript=COALESCE(?4, final_transcript),
                   notice=COALESCE(?5, notice),
                   notice_state=CASE WHEN ?5 IS NULL THEN notice_state ELSE 'pending' END,
                   notice_until=COALESCE(?6, notice_until)
                 WHERE id=?1 AND (status NOT IN {TERMINAL_STATUSES} OR status=?2)"
            ),
            params![
                id,
                status,
                updated_at,
                transcript,
                notice.map(|(text, _)| text),
                notice.map(|(_, until)| until),
            ],
        )?;
        record_transition(
            &tx,
            id,
            from.as_deref(),
            status,
            updated_at,
            actor,
            changed == 1,
            reason,
        )?;
        tx.commit()?;
        Ok(write_outcome(changed, from))
    }

    pub fn run_transitions(&self, run_id: &str) -> Result<Vec<RunTransition>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT from_status, to_status, at, actor, applied, reason
             FROM run_transitions WHERE run_id=?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![run_id], |r| {
            Ok(RunTransition {
                from_status: r.get(0)?,
                to_status: r.get(1)?,
                at: r.get(2)?,
                actor: r.get(3)?,
                applied: r.get::<_, i64>(4)? == 1,
                reason: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn nightly_review(&self, event_id: &str) -> Result<Option<NightlyReview>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT event_id, created_at, report_json FROM nightly_reviews WHERE event_id=?1",
            params![event_id],
            nightly_review_row,
        )
        .optional()?)
    }

    pub fn latest_nightly_review(&self) -> Result<Option<NightlyReview>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT event_id, created_at, report_json FROM nightly_reviews
             ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [],
            nightly_review_row,
        )
        .optional()?)
    }

    pub fn insert_nightly_review(&self, review: &NightlyReview) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let changed = c.execute(
            "INSERT OR IGNORE INTO nightly_reviews (event_id, created_at, report_json)
             VALUES (?1, ?2, ?3)",
            params![review.event_id, review.created_at, review.report_json],
        )?;
        Ok(changed == 1)
    }

    pub fn record_run_cost(
        &self,
        run_id: &str,
        key: &str,
        from_ms: i64,
        to_ms: i64,
        total: Option<f64>,
    ) -> Result<Option<f64>> {
        let c = self.conn.lock().unwrap();
        let prefix = format!("{key}@");
        let mut stmt = c.prepare(
            "SELECT cost_source FROM runs
             WHERE id != ?1 AND cost_source IS NOT NULL AND substr(cost_source, 1, ?2) = ?3",
        )?;
        let taken: Vec<String> = stmt
            .query_map(
                params![run_id, prefix.chars().count() as i64, prefix],
                |r| r.get(0),
            )?
            .collect::<std::result::Result<_, _>>()?;
        let overlaps = taken.iter().any(|source| {
            source
                .strip_prefix(&prefix)
                .and_then(|w| w.split_once(".."))
                .and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)))
                .is_none_or(|(a, b)| from_ms <= b && a <= to_ms)
        });
        let counted = total.filter(|_| !overlaps);
        let source = counted.map(|_| format!("{prefix}{from_ms}..{to_ms}"));
        c.execute(
            "UPDATE runs SET cost_usd = ?2, cost_source = ?3 WHERE id = ?1",
            params![run_id, counted, source],
        )?;
        Ok(counted)
    }

    pub fn sent_run_costs(&self, since: &str) -> Result<Vec<Option<f64>>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT cost_usd FROM runs
             WHERE (created_at >= ?1 OR updated_at >= ?1)
               AND pane_id LIKE 'paseo:%' AND pane_id != 'paseo:pending'
               AND status NOT IN ('queued','working','blocked')",
        )?;
        let costs = stmt
            .query_map(params![since], |r| r.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(costs)
    }

    pub fn report_rows(&self, since: &str) -> Result<Vec<ReportRun>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT r.id, r.project_id, r.status, r.updated_at, r.last_signal_at, r.attempts,
                    r.follow_up_of, r.provider, r.fallback_reason,
                    r.cost_usd, (r.pane_id LIKE 'paseo:%' AND r.pane_id != 'paseo:pending'),
                    (SELECT verification FROM run_results WHERE run_id=r.id AND stale=0 ORDER BY id DESC LIMIT 1)
             FROM runs r
             WHERE r.created_at >= ?1 OR r.updated_at >= ?1
                OR r.status IN ('queued','working','blocked')
             ORDER BY r.created_at, r.rowid",
        )?;
        let mut rows = stmt
            .query_map(params![since], |r| {
                Ok(ReportRun {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    status: r.get(2)?,
                    updated_at: r.get(3)?,
                    last_signal_at: r.get(4)?,
                    attempts: r.get(5)?,
                    follow_up_of: r.get(6)?,
                    provider: r.get(7)?,
                    fallback_reason: r.get(8)?,
                    cost: r.get(9)?,
                    sent: r.get(10)?,
                    verification: r.get(11)?,
                    transitions: Vec::new(),
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut by_run: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut stmt = c.prepare(
            "SELECT run_id, at, to_status FROM run_transitions WHERE applied=1 ORDER BY id",
        )?;
        let moves = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, String>(2)?),
            ))
        })?;
        for m in moves {
            let (run_id, step) = m?;
            by_run.entry(run_id).or_default().push(step);
        }
        for row in &mut rows {
            row.transitions = by_run.remove(&row.id).unwrap_or_default();
        }
        Ok(rows)
    }

    pub fn pending_notices(&self) -> Result<Vec<(String, String, String, String)>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT id, caller, notice, notice_until FROM runs
             WHERE notice_state='pending' AND caller IS NOT NULL AND notice IS NOT NULL
             ORDER BY updated_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn set_notice_state(&self, run_id: &str, state: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET notice_state=?2 WHERE id=?1",
            params![run_id, state],
        )?;
        Ok(())
    }

    pub fn run_notice_state(&self, id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT notice_state FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    pub fn insert_inbox_message(
        &self,
        recipient: &str,
        corr: &str,
        project_id: &str,
        kind: &str,
        body: &str,
        created_at: &str,
    ) -> Result<i64> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO inbox(recipient, corr, project_id, kind, body, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![recipient, corr, project_id, kind, body, created_at],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn next_inbox_message(&self, recipient: &str) -> Result<Option<InboxMessage>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT seq, recipient, corr, project_id, kind, body, created_at, acked_at,
                    attempts, dead_at
             FROM inbox
             WHERE recipient=?1 AND acked_at IS NULL AND dead_at IS NULL
             ORDER BY seq ASC LIMIT 1",
        )?;
        let mut rows = stmt.query(params![recipient])?;
        Ok(rows.next()?.map(|r| InboxMessage {
            seq: r.get_unwrap(0),
            recipient: r.get_unwrap(1),
            corr: r.get_unwrap(2),
            project_id: r.get_unwrap(3),
            kind: r.get_unwrap(4),
            body: r.get_unwrap(5),
            created_at: r.get_unwrap(6),
            acked_at: r.get_unwrap(7),
            attempts: r.get_unwrap(8),
            dead_at: r.get_unwrap(9),
        }))
    }

    pub fn ack_inbox_message(&self, seq: i64, acked_at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE inbox SET acked_at=?2 WHERE seq=?1",
            params![seq, acked_at],
        )?;
        Ok(())
    }

    pub fn fail_inbox_message(&self, seq: i64, dead_at_attempts: i64, now: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE inbox SET attempts=attempts+1,
                    dead_at=CASE WHEN attempts+1 >= ?2 THEN ?3 ELSE dead_at END
             WHERE seq=?1",
            params![seq, dead_at_attempts, now],
        )?;
        Ok(c.query_row(
            "SELECT dead_at IS NOT NULL FROM inbox WHERE seq=?1",
            params![seq],
            |r| r.get(0),
        )?)
    }

    pub fn prune_inbox(&self, acked_before: &str) -> Result<usize> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "DELETE FROM inbox WHERE acked_at IS NOT NULL AND acked_at < ?1",
            params![acked_before],
        )?)
    }

    pub fn insert_task(&self, corr: &str, project_id: &str, at: &str) -> Result<bool> {
        self.insert_task_with_origin(corr, project_id, at, None)
    }

    pub fn insert_task_with_origin(
        &self,
        corr: &str,
        project_id: &str,
        at: &str,
        origin: Option<TaskOrigin>,
    ) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "INSERT OR IGNORE INTO tasks(corr, project_id, state, created_at, changed_at, origin)
             VALUES(?1, ?2, 'open', ?3, ?3, ?4)",
            params![corr, project_id, at, origin.map(TaskOrigin::as_str)],
        )? == 1)
    }

    pub fn get_task(&self, corr: &str) -> Result<Option<WdTask>> {
        Ok(self.select_tasks("WHERE corr=?1", params![corr])?.pop())
    }

    pub fn list_open_tasks(&self) -> Result<Vec<WdTask>> {
        self.select_tasks(
            "WHERE state='open' ORDER BY created_at ASC, corr ASC",
            params![],
        )
    }

    fn select_tasks(&self, filter: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<WdTask>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(&format!(
            "SELECT corr, project_id, leader_id, state, created_at, last_delivered_at,
                    last_mail_at, nudged_at, progress_sent_at, changed_at, board_sent_at, origin
             FROM tasks {filter}"
        ))?;
        let rows = stmt.query_map(args, |r| {
            Ok(WdTask {
                corr: r.get(0)?,
                project_id: r.get(1)?,
                leader_id: r.get(2)?,
                state: r.get(3)?,
                created_at: r.get(4)?,
                last_delivered_at: r.get(5)?,
                last_mail_at: r.get(6)?,
                nudged_at: r.get(7)?,
                progress_sent_at: r.get(8)?,
                changed_at: r.get(9)?,
                board_sent_at: r.get(10)?,
                origin: r
                    .get::<_, Option<String>>(11)?
                    .and_then(|v| TaskOrigin::parse(&v).ok()),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn update_task(&self, set: &str, corr: &str, args: &[&str]) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let mut values: Vec<&dyn rusqlite::ToSql> = vec![&corr];
        values.extend(args.iter().map(|a| a as &dyn rusqlite::ToSql));
        c.execute(
            &format!("UPDATE tasks SET {set} WHERE corr=?1"),
            values.as_slice(),
        )?;
        Ok(())
    }

    pub fn mark_task_delivered(&self, corr: &str, leader_id: &str, at: &str) -> Result<()> {
        self.update_task(
            "leader_id=?2, last_delivered_at=?3, nudged_at=NULL, progress_sent_at=NULL,
             changed_at=?3",
            corr,
            &[leader_id, at],
        )
    }

    pub fn mark_task_mail(&self, corr: &str, at: &str) -> Result<()> {
        self.update_task("last_mail_at=?2, changed_at=?2", corr, &[at])
    }

    pub fn set_hold(&self, leader_id: &str, why: &str, set_at: &str, until: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO leader_holds(leader_id, why, set_at, until) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(leader_id) DO UPDATE SET why=?2, set_at=?3, until=?4",
            params![leader_id, why, set_at, until],
        )?;
        Ok(())
    }

    pub fn release_hold(&self, leader_id: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "DELETE FROM leader_holds WHERE leader_id=?1",
            params![leader_id],
        )? == 1)
    }

    pub fn live_hold(&self, leader_id: &str, now: &str) -> Result<Option<LeaderHold>> {
        let c = self.conn.lock().unwrap();
        Ok(c.query_row(
            "SELECT leader_id, why, set_at, until FROM leader_holds
             WHERE leader_id=?1 AND until>?2",
            params![leader_id, now],
            |r| {
                Ok(LeaderHold {
                    leader_id: r.get(0)?,
                    why: r.get(1)?,
                    set_at: r.get(2)?,
                    until: r.get(3)?,
                })
            },
        )
        .optional()?)
    }

    pub fn stamp_late_reply(&self, run_id: &str, at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE runs SET late_reply_at=?2 WHERE id=?1",
            params![run_id, at],
        )?;
        Ok(())
    }

    pub fn close_task(&self, corr: &str, at: &str) -> Result<()> {
        self.update_task("state='closed', changed_at=?2", corr, &[at])
    }

    pub fn set_task_nudged(&self, corr: &str, at: &str) -> Result<()> {
        self.update_task("nudged_at=?2", corr, &[at])
    }

    pub fn set_task_progress_sent(&self, corr: &str, at: &str) -> Result<()> {
        self.update_task("progress_sent_at=?2", corr, &[at])
    }

    pub fn stamp_board_sent(&self, at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute("UPDATE tasks SET board_sent_at=?1", params![at])?;
        Ok(())
    }

    pub fn insert_permission_request(&self, r: &PermissionRequest) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "INSERT OR IGNORE INTO permission_requests
                 (req_id, corr, leader_id, tool, description, seen_at, answered_at, closed_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                r.req_id,
                r.corr,
                r.leader_id,
                r.tool,
                r.description,
                r.seen_at,
                r.answered_at,
                r.closed_at
            ],
        )? == 1)
    }

    pub fn unanswered_permission_requests(&self, corr: &str) -> Result<Vec<PermissionRequest>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT req_id, corr, leader_id, tool, description, seen_at, answered_at, closed_at
             FROM permission_requests
             WHERE corr=?1 AND answered_at IS NULL AND closed_at IS NULL
             ORDER BY seen_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map(params![corr], |r| {
            Ok(PermissionRequest {
                req_id: r.get(0)?,
                corr: r.get(1)?,
                leader_id: r.get(2)?,
                tool: r.get(3)?,
                description: r.get(4)?,
                seen_at: r.get(5)?,
                answered_at: r.get(6)?,
                closed_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn open_permission_requests(&self) -> Result<Vec<PermissionRequest>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT req_id, corr, leader_id, tool, description, seen_at, answered_at, closed_at
             FROM permission_requests
             WHERE answered_at IS NULL AND closed_at IS NULL
             ORDER BY seen_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PermissionRequest {
                req_id: r.get(0)?,
                corr: r.get(1)?,
                leader_id: r.get(2)?,
                tool: r.get(3)?,
                description: r.get(4)?,
                seen_at: r.get(5)?,
                answered_at: r.get(6)?,
                closed_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn answer_permission_request(&self, req_id: &str, at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE permission_requests SET answered_at=?2 WHERE req_id=?1",
            params![req_id, at],
        )?;
        Ok(())
    }

    pub fn close_permission_request(&self, req_id: &str, at: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "UPDATE permission_requests SET closed_at=?2 WHERE req_id=?1",
            params![req_id, at],
        )?;
        Ok(())
    }

    pub fn permission_request_ids(&self, corr: &str) -> Result<Vec<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT req_id FROM permission_requests WHERE corr=?1")?;
        let rows = stmt.query_map(params![corr], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn insert_intake_item(&self, i: &IntakeItem) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "INSERT OR IGNORE INTO intake_items
                 (item_key, source, item_id, title, url, project, confidence, reason,
                  verdict, run_id, notified, first_seen)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                i.key,
                i.source,
                i.item_id,
                i.title,
                i.url,
                i.project,
                i.confidence,
                i.reason,
                i.verdict.as_str(),
                i.run_id,
                i.notified,
                i.first_seen
            ],
        )? == 1)
    }

    pub fn list_intake_items(&self, verdict: IntakeVerdict) -> Result<Vec<IntakeItem>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT item_key, source, item_id, title, url, project, confidence, reason,
                    verdict, run_id, notified, first_seen
             FROM intake_items WHERE verdict=?1 ORDER BY first_seen, rowid",
        )?;
        let rows = stmt.query_map(params![verdict.as_str()], |r| {
            Ok(IntakeItem {
                key: r.get(0)?,
                source: r.get(1)?,
                item_id: r.get(2)?,
                title: r.get(3)?,
                url: r.get(4)?,
                project: r.get(5)?,
                confidence: r.get(6)?,
                reason: r.get(7)?,
                verdict,
                run_id: r.get(9)?,
                notified: r.get(10)?,
                first_seen: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_intake_notified(&self, keys: &[String]) -> Result<()> {
        let c = self.conn.lock().unwrap();
        for key in keys {
            c.execute(
                "UPDATE intake_items SET notified=1 WHERE item_key=?1",
                params![key],
            )?;
        }
        Ok(())
    }

    pub fn upsert_upkeep_tick(&self, t: &UpkeepTick) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO upkeep_ticks (project_id, ticked_at, outcome, detail)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(project_id) DO UPDATE SET
                 ticked_at=excluded.ticked_at,
                 outcome=excluded.outcome,
                 detail=excluded.detail",
            params![t.project_id, t.ticked_at, t.outcome, t.detail],
        )?;
        Ok(())
    }

    pub fn list_upkeep_ticks(&self) -> Result<Vec<UpkeepTick>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT project_id, ticked_at, outcome, detail FROM upkeep_ticks ORDER BY project_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UpkeepTick {
                project_id: r.get(0)?,
                ticked_at: r.get(1)?,
                outcome: r.get(2)?,
                detail: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn upsert_upkeep_dispatch(&self, d: &UpkeepDispatch) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO upkeep_dispatches (project_id, kind, request_id, run_id, dispatched_at)
             VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_id, kind) DO UPDATE SET
                 request_id=excluded.request_id,
                 run_id=excluded.run_id,
                 dispatched_at=excluded.dispatched_at",
            params![
                d.project_id,
                d.kind,
                d.request_id,
                d.run_id,
                d.dispatched_at
            ],
        )?;
        Ok(())
    }

    pub fn list_upkeep_dispatches(&self) -> Result<Vec<UpkeepDispatch>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT project_id, kind, request_id, run_id, dispatched_at
             FROM upkeep_dispatches ORDER BY project_id, kind",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(UpkeepDispatch {
                project_id: r.get(0)?,
                kind: r.get(1)?,
                request_id: r.get(2)?,
                run_id: r.get(3)?,
                dispatched_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn prune_tasks(&self, before: &str) -> Result<usize> {
        let c = self.conn.lock().unwrap();
        let tasks = c.execute(
            "DELETE FROM tasks WHERE state='closed' AND changed_at < ?1",
            params![before],
        )?;
        let requests = c.execute(
            "DELETE FROM permission_requests WHERE closed_at < ?1 OR answered_at < ?1",
            params![before],
        )?;
        Ok(tasks + requests)
    }

    pub fn set_run_reply_route(&self, run_id: &str, route: &RouteId) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE runs SET reply_route=?2 WHERE id=?1 AND reply_route IS NULL",
            params![run_id, route.as_str()],
        )? == 1)
    }

    pub fn run_reply_route(&self, run_id: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT reply_route FROM runs WHERE id=?1")?;
        let mut rows = stmt.query(params![run_id])?;
        Ok(rows
            .next()?
            .and_then(|r| r.get::<_, Option<String>>(0).ok())
            .flatten())
    }

    pub fn accept_reply_event(&self, event: &ReplyEvent, now: &str) -> Result<bool> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO reply_events(event_id, route_id, project_id, run_id, kind, status, text, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event.event_id,
                event.route_id,
                event.project_id,
                event.run_id,
                event.kind.as_str(),
                event.status,
                event.text,
                event.created_at,
            ],
        )?;
        if inserted == 1 {
            tx.execute(
                "INSERT INTO reply_deliveries(event_id, state, attempts, next_at)
                 VALUES(?1, 'pending', 0, ?2)",
                params![event.event_id, now],
            )?;
        }
        tx.commit()?;
        Ok(inserted == 1)
    }

    pub fn due_reply_deliveries(&self, now: &str, limit: usize) -> Result<Vec<ReplyDelivery>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT e.event_id, e.route_id, e.project_id, e.run_id, e.kind, e.status, e.text, e.created_at,
                    d.state, d.attempts, d.next_at, d.last_error, d.delivered_at
             FROM reply_deliveries d
             JOIN reply_events e ON e.event_id = d.event_id
             WHERE d.state = 'pending' AND d.next_at <= ?1
             ORDER BY d.next_at ASC, d.event_id ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![now, limit as i64], row_to_reply_delivery)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn mark_reply_delivered(&self, event_id: &str, now: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE reply_deliveries
             SET state='delivered', delivered_at=?2, last_error=NULL
             WHERE event_id=?1 AND state='pending'",
            params![event_id, now],
        )? == 1)
    }

    pub fn fail_reply_delivery(
        &self,
        event_id: &str,
        attempts: i64,
        next_at: &str,
        err: &str,
    ) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE reply_deliveries
             SET attempts=?2, next_at=?3, last_error=?4
             WHERE event_id=?1 AND state='pending'",
            params![event_id, attempts, next_at, err],
        )? == 1)
    }

    pub fn mark_reply_dead(&self, event_id: &str, err: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE reply_deliveries
             SET state='dead', attempts=attempts+1, last_error=?2
             WHERE event_id=?1 AND state='pending'",
            params![event_id, err],
        )? == 1)
    }

    pub fn mark_reply_route_error(&self, event_id: &str, err: &str) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute(
            "UPDATE reply_deliveries
             SET state='route_error', last_error=?2
             WHERE event_id=?1 AND state='pending'",
            params![event_id, err],
        )? == 1)
    }

    pub fn reply_delivery_counts(&self) -> Result<(i64, i64, i64, i64)> {
        let c = self.conn.lock().unwrap();
        let row = c.query_row(
            "SELECT
                 COALESCE(SUM(CASE WHEN state='pending' THEN 1 ELSE 0 END), 0),
                 COALESCE(SUM(CASE WHEN state='delivered' THEN 1 ELSE 0 END), 0),
                 COALESCE(SUM(CASE WHEN state='dead' THEN 1 ELSE 0 END), 0),
                 COALESCE(SUM(CASE WHEN state='route_error' THEN 1 ELSE 0 END), 0)
             FROM reply_deliveries",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        Ok(row)
    }

    pub fn reply_events_for_run(&self, run_id: &str) -> Result<Vec<ReplyDelivery>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT e.event_id, e.route_id, e.project_id, e.run_id, e.kind, e.status, e.text, e.created_at,
                    d.state, d.attempts, d.next_at, d.last_error, d.delivered_at
             FROM reply_events e
             JOIN reply_deliveries d ON d.event_id = e.event_id
             WHERE e.run_id = ?1
             ORDER BY e.created_at ASC, e.event_id ASC",
        )?;
        let rows = stmt.query_map(params![run_id], row_to_reply_delivery)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn failed_reply_deliveries(&self) -> Result<Vec<ReplyDelivery>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare(
            "SELECT e.event_id, e.route_id, e.project_id, e.run_id, e.kind, e.status, e.text, e.created_at,
                    d.state, d.attempts, d.next_at, d.last_error, d.delivered_at
             FROM reply_deliveries d
             JOIN reply_events e ON e.event_id = d.event_id
             WHERE d.state IN ('dead', 'route_error')
             ORDER BY e.created_at ASC, e.event_id ASC",
        )?;
        let rows = stmt.query_map([], row_to_reply_delivery)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn row_to_reply_delivery(r: &rusqlite::Row) -> rusqlite::Result<ReplyDelivery> {
    let kind_raw: String = r.get(4)?;
    let kind = ReplyKind::parse(&kind_raw).map_err(|msg| {
        rusqlite::Error::FromSqlConversionFailure(
            4,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    })?;
    let state_raw: String = r.get(8)?;
    let state = DeliveryState::parse(&state_raw).map_err(|msg| {
        rusqlite::Error::FromSqlConversionFailure(
            8,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, msg)),
        )
    })?;
    Ok(ReplyDelivery {
        event: ReplyEvent {
            event_id: r.get(0)?,
            route_id: r.get(1)?,
            project_id: r.get(2)?,
            run_id: r.get(3)?,
            kind,
            status: r.get(5)?,
            text: r.get(6)?,
            created_at: r.get(7)?,
        },
        state,
        attempts: r.get(9)?,
        next_at: r.get(10)?,
        last_error: r.get(11)?,
        delivered_at: r.get(12)?,
    })
}

fn current_status(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT status FROM runs WHERE id=?1", params![id], |r| {
            r.get(0)
        })
        .optional()?)
}

#[allow(clippy::too_many_arguments)]
fn record_transition(
    conn: &Connection,
    id: &str,
    from: Option<&str>,
    to: &str,
    at: &str,
    actor: &str,
    applied: bool,
    reason: Option<&str>,
) -> Result<()> {
    if from.is_none() {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO run_transitions(run_id, from_status, to_status, at, actor, applied, reason)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, from, to, at, actor, applied as i64, reason],
    )?;
    Ok(())
}

fn write_outcome(changed: usize, from: Option<String>) -> StatusWrite {
    match (changed, from) {
        (1, _) => StatusWrite::Applied,
        (_, Some(current)) => StatusWrite::Refused { current },
        (_, None) => StatusWrite::Missing,
    }
}

/// Ordered, append-only migration steps.
///
/// `SCHEMA` above only ever runs `CREATE TABLE IF NOT EXISTS`, so a database
/// created by an older build keeps its old columns forever — anything new has to
/// be added here instead. To add a migration, append one entry; never edit or
/// reorder an existing one, because databases in the field have already run it.
///
/// This is SQLite's own `PRAGMA user_version` convention, which is also what
/// crates like `rusqlite_migration` implement underneath. With a single step,
/// that crate would only wrap this list, so the dependency is not earned yet;
/// the shape here is deliberately the one it expects, so adopting it later is a
/// mechanical swap rather than a redesign.
type MigrationStep = (i64, fn(&Connection) -> Result<()>);
const MIGRATIONS: &[MigrationStep] = &[
    (2, migration_2_orchestration_enabled),
    (3, migration_3_runs_feature),
    (4, migration_4_runs_final_transcript),
    (5, migration_5_runs_request),
    (6, migration_6_runs_notice),
    (7, migration_7_inbox),
    (8, migration_8_tasks),
    (9, migration_9_runs_session),
    (10, migration_10_runs_follow_up),
    (11, migration_11_runs_handoff),
    (12, migration_12_leader_holds),
    (14, migration_14_drop_file_store),
    (15, migration_15_intake_items),
    (16, migration_16_tasks_origin),
    (17, migration_17_upkeep),
    (18, migration_18_runs_leader_runtime),
    (19, migration_19_reply_routes),
    (20, migration_20_inbox_answered),
    (21, migration_21_run_transitions),
    (22, migration_22_run_results),
    (23, migration_23_run_modes),
    (24, migration_24_run_deps),
    (25, migration_25_run_continuation),
    (26, migration_26_goals),
    (27, migration_27_nightly_reviews),
    (28, migration_28_run_routing),
    (29, migration_29_verdicts),
    (30, migration_30_run_cost),
    (31, migration_31_delivery_phase),
];

/// Schema version this build expects — the last entry in [`MIGRATIONS`].
pub const SCHEMA_VERSION: i64 = 31;

/// Bring an existing database up to [`SCHEMA_VERSION`].
///
/// Every step is additive (no row is dropped or rewritten) and stamps
/// `user_version` as soon as it finishes, so a run interrupted halfway resumes at
/// the next unfinished step instead of redoing completed ones, and running this
/// against an up-to-date database is a no-op.
fn migrate(conn: &Connection) -> Result<()> {
    let mut version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (target, step) in MIGRATIONS {
        if version >= *target {
            continue;
        }
        step(conn)?;
        conn.pragma_update(None, "user_version", target)?;
        version = *target;
    }
    Ok(())
}

fn migration_27_nightly_reviews(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS nightly_reviews (
            event_id TEXT PRIMARY KEY,
            created_at TEXT NOT NULL,
            report_json TEXT NOT NULL
         );",
    )?;
    Ok(())
}

fn migration_26_goals(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS goals (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS goal_tasks (
            goal_id TEXT NOT NULL,
            project_id TEXT NOT NULL,
            task_id TEXT NOT NULL,
            run_id TEXT,
            required INTEGER NOT NULL DEFAULT 1,
            UNIQUE(goal_id, project_id, task_id)
         );
         CREATE TABLE IF NOT EXISTS goal_artifacts (
            goal_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            subject TEXT NOT NULL,
            project_id TEXT,
            ref TEXT NOT NULL,
            recorded_at TEXT NOT NULL,
            UNIQUE(goal_id, kind, subject)
         );
         CREATE TABLE IF NOT EXISTS goal_requirements (
            goal_id TEXT NOT NULL,
            artifact_kind TEXT NOT NULL,
            UNIQUE(goal_id, artifact_kind)
         );",
    )?;
    Ok(())
}

fn migration_25_run_continuation(conn: &Connection) -> Result<()> {
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs {
        for column in ["continuation", "continuation_reason"] {
            if !has_column(conn, "runs", column)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_24_run_deps(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS run_deps (
            run_id TEXT NOT NULL,
            depends_on TEXT NOT NULL,
            PRIMARY KEY (run_id, depends_on)
         );
         CREATE INDEX IF NOT EXISTS idx_run_deps_depends_on ON run_deps(depends_on);",
    )?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerdictStored {
    New,
    Stale,
    Duplicate,
}

const FUTURE_SKEW_SECS: i64 = 300;

fn is_past_receipt(generated_at: &str, received_at: &str, skew_secs: i64) -> bool {
    use time::format_description::well_known::Rfc3339;
    use time::OffsetDateTime;
    match (
        OffsetDateTime::parse(generated_at, &Rfc3339),
        OffsetDateTime::parse(received_at, &Rfc3339),
    ) {
        (Ok(generated), Ok(received)) => generated - received > time::Duration::seconds(skew_secs),
        _ => false,
    }
}

fn is_older(candidate: &str, newest: &str) -> bool {
    use time::format_description::well_known::Rfc3339;
    use time::OffsetDateTime;
    match (
        OffsetDateTime::parse(candidate, &Rfc3339),
        OffsetDateTime::parse(newest, &Rfc3339),
    ) {
        (Ok(a), Ok(b)) => a < b,
        _ => candidate < newest,
    }
}

fn migration_29_verdicts(conn: &Connection) -> Result<()> {
    let table = |name: &str| -> Result<bool> {
        Ok(conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
            params![name],
            |r| r.get::<_, i64>(0),
        )? == 1)
    };
    if table("run_results")? {
        for (column, ddl) in [
            ("event_id", "TEXT"),
            ("generated_at", "TEXT"),
            ("stale", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            if !has_column(conn, "run_results", column)? {
                conn.execute(
                    &format!("ALTER TABLE run_results ADD COLUMN {column} {ddl}"),
                    [],
                )?;
            }
        }
        conn.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_run_results_event
                ON run_results(project_id, request_id, event_id) WHERE event_id IS NOT NULL;
             UPDATE run_results SET verification='unverified'
                WHERE schema LIKE 'bee.result/%' AND verification <> 'unverified';",
        )?;
    }
    if table("runs")? && !has_column(conn, "runs", "request")? {
        conn.execute("ALTER TABLE runs ADD COLUMN request TEXT", [])?;
    }
    Ok(())
}

fn migration_31_delivery_phase(conn: &Connection) -> Result<()> {
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs && !has_column(conn, "runs", "delivery_phase")? {
        conn.execute("ALTER TABLE runs ADD COLUMN delivery_phase TEXT", [])?;
    }
    Ok(())
}

fn migration_30_run_cost(conn: &Connection) -> Result<()> {
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs {
        for (column, ddl) in [("cost_usd", "REAL"), ("cost_source", "TEXT")] {
            if !has_column(conn, "runs", column)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {column} {ddl}"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_28_run_routing(conn: &Connection) -> Result<()> {
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs {
        for column in ["provider", "fallback_reason"] {
            if !has_column(conn, "runs", column)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_23_run_modes(conn: &Connection) -> Result<()> {
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs {
        for column in ["leader_mode_requested", "leader_mode_effective"] {
            if !has_column(conn, "runs", column)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_22_run_results(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS run_results (
            id INTEGER PRIMARY KEY,
            run_id TEXT,
            request_id TEXT,
            project_id TEXT NOT NULL,
            schema TEXT,
            digest TEXT NOT NULL,
            raw TEXT NOT NULL,
            verification TEXT NOT NULL,
            reasons TEXT NOT NULL,
            bee_claim TEXT,
            received_at TEXT NOT NULL,
            late INTEGER NOT NULL DEFAULT 0,
            UNIQUE(project_id, request_id, digest)
         );
         CREATE INDEX IF NOT EXISTS idx_run_results_run ON run_results(run_id);
         CREATE TABLE IF NOT EXISTS run_acceptance (
            run_id TEXT PRIMARY KEY,
            state TEXT NOT NULL,
            actor TEXT NOT NULL CHECK (actor = 'human'),
            at TEXT NOT NULL,
            note TEXT
         );",
    )?;
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs {
        for column in ["expected_revision", "criteria"] {
            if !has_column(conn, "runs", column)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {column} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_21_run_transitions(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS run_transitions (
            id INTEGER PRIMARY KEY,
            run_id TEXT NOT NULL,
            from_status TEXT,
            to_status TEXT NOT NULL,
            at TEXT NOT NULL,
            actor TEXT NOT NULL,
            applied INTEGER NOT NULL,
            reason TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_run_transitions_run ON run_transitions(run_id);",
    )?;
    let has_runs = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get::<_, i64>(0),
    )? == 1;
    if has_runs && !has_column(conn, "runs", "last_signal_at")? {
        conn.execute("ALTER TABLE runs ADD COLUMN last_signal_at TEXT", [])?;
    }
    Ok(())
}

fn migration_20_inbox_answered(conn: &Connection) -> Result<()> {
    let has = |name: &str| -> Result<bool> {
        Ok(conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
            params![name],
            |r| r.get::<_, i64>(0),
        )? == 1)
    };
    if !has("inbox")? || has_column(conn, "inbox", "answered_at")? {
        return Ok(());
    }
    conn.execute("ALTER TABLE inbox ADD COLUMN answered_at TEXT", [])?;
    if has("tasks")? {
        conn.execute(
            "UPDATE inbox SET answered_at=created_at
             WHERE kind='question' AND corr IN (SELECT corr FROM tasks WHERE state='closed')",
            [],
        )?;
    }
    if has("runs")? && has_column(conn, "runs", "request_id")? {
        conn.execute(
            "UPDATE inbox SET answered_at=created_at
             WHERE kind='question' AND answered_at IS NULL AND EXISTS (
                 SELECT 1 FROM runs r
                 WHERE (r.request_id=inbox.corr OR substr(r.request_id,1,length(inbox.corr)+1)=inbox.corr||':')
                   AND r.created_at > inbox.created_at)",
            [],
        )?;
    }
    Ok(())
}

fn migration_19_reply_routes(conn: &Connection) -> Result<()> {
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 && !has_column(conn, "runs", "reply_route")? {
        conn.execute("ALTER TABLE runs ADD COLUMN reply_route TEXT", [])?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reply_events (
             event_id TEXT PRIMARY KEY,
             route_id TEXT NOT NULL,
             project_id TEXT NOT NULL,
             run_id TEXT NOT NULL,
             kind TEXT NOT NULL,
             status TEXT NOT NULL,
             text TEXT NOT NULL,
             created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS reply_deliveries (
             event_id TEXT PRIMARY KEY REFERENCES reply_events(event_id),
             state TEXT NOT NULL,
             attempts INTEGER NOT NULL DEFAULT 0,
             next_at TEXT NOT NULL,
             last_error TEXT,
             delivered_at TEXT
         );",
    )?;
    Ok(())
}

fn migration_18_runs_leader_runtime(conn: &Connection) -> Result<()> {
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 {
        for col in ["leader_provider", "leader_mode", "leader_thinking"] {
            if !has_column(conn, "runs", col)? {
                conn.execute(&format!("ALTER TABLE runs ADD COLUMN {col} TEXT"), [])?;
            }
        }
    }
    Ok(())
}

fn migration_17_upkeep(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS upkeep_ticks (
             project_id TEXT PRIMARY KEY,
             ticked_at TEXT NOT NULL,
             outcome TEXT NOT NULL,
             detail TEXT NOT NULL DEFAULT ''
         );
         CREATE TABLE IF NOT EXISTS upkeep_dispatches (
             project_id TEXT NOT NULL,
             kind TEXT NOT NULL,
             request_id TEXT NOT NULL,
             run_id TEXT NOT NULL,
             dispatched_at TEXT NOT NULL,
             PRIMARY KEY (project_id, kind)
         );",
    )?;
    Ok(())
}

fn migration_16_tasks_origin(conn: &Connection) -> Result<()> {
    let tasks: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='tasks'",
        [],
        |r| r.get(0),
    )?;
    if tasks == 1 && !has_column(conn, "tasks", "origin")? {
        conn.execute("ALTER TABLE tasks ADD COLUMN origin TEXT", [])?;
    }
    Ok(())
}

fn migration_15_intake_items(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS intake_items (
             item_key TEXT PRIMARY KEY,
             source TEXT NOT NULL,
             item_id TEXT NOT NULL,
             title TEXT NOT NULL,
             url TEXT NOT NULL,
             project TEXT,
             confidence REAL NOT NULL,
             reason TEXT NOT NULL,
             verdict TEXT NOT NULL,
             run_id TEXT,
             notified INTEGER NOT NULL DEFAULT 0,
             first_seen TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_intake_verdict ON intake_items(verdict, first_seen);",
    )?;
    Ok(())
}

fn migration_14_drop_file_store(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS files_fts;
         DROP TABLE IF EXISTS links;
         DROP TABLE IF EXISTS files;",
    )?;
    Ok(())
}

/// v2 (D6) — per-project orchestrator-dispatch opt-in. `runs` (D7) is a
/// brand-new table, so `SCHEMA`'s `CREATE TABLE IF NOT EXISTS` already covers
/// both fresh and legacy databases without a migration step; only the new
/// `projects` column needs one, for the same reason `path_hash` did.
fn migration_2_orchestration_enabled(conn: &Connection) -> Result<()> {
    if !has_column(conn, "projects", "orchestration_enabled")? {
        conn.execute(
            "ALTER TABLE projects ADD COLUMN orchestration_enabled INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

/// v3 (board-run-actions D3) — which bee feature a run was started for. The
/// per-feature run lock reads it, so it has to be a column the store can
/// filter on rather than something inferred from the task text. Nullable
/// with no default: a run that is not a board run genuinely has no feature,
/// and every row written before this column existed is exactly that.
fn migration_3_runs_feature(conn: &Connection) -> Result<()> {
    if !has_column(conn, "runs", "feature")? {
        conn.execute("ALTER TABLE runs ADD COLUMN feature TEXT", [])?;
    }
    Ok(())
}

/// v4 (dispatch-submit-and-reclaim P2-4) — the transcript a run finished
/// with. Once a finished run's pane can be closed, the pane is no longer
/// there to re-read, so the answer a repeat await gets has to be one the
/// store already holds. Nullable with no default, for the same reason
/// `feature` is: a run still working genuinely has no final transcript, and
/// so does every row written before this column existed.
fn migration_4_runs_final_transcript(conn: &Connection) -> Result<()> {
    if !has_column(conn, "runs", "final_transcript")? {
        conn.execute("ALTER TABLE runs ADD COLUMN final_transcript TEXT", [])?;
    }
    Ok(())
}

fn migration_5_runs_request(conn: &Connection) -> Result<()> {
    if !has_column(conn, "runs", "request_id")? {
        conn.execute("ALTER TABLE runs ADD COLUMN request_id TEXT", [])?;
    }
    if !has_column(conn, "runs", "caller")? {
        conn.execute("ALTER TABLE runs ADD COLUMN caller TEXT", [])?;
    }
    if !has_column(conn, "runs", "attempts")? {
        conn.execute(
            "ALTER TABLE runs ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_runs_request ON runs(project_id, request_id)
         WHERE request_id IS NOT NULL",
        [],
    )?;
    Ok(())
}

fn migration_6_runs_notice(conn: &Connection) -> Result<()> {
    if !has_column(conn, "runs", "notice")? {
        conn.execute("ALTER TABLE runs ADD COLUMN notice TEXT", [])?;
    }
    if !has_column(conn, "runs", "notice_state")? {
        conn.execute("ALTER TABLE runs ADD COLUMN notice_state TEXT", [])?;
    }
    if !has_column(conn, "runs", "notice_until")? {
        conn.execute("ALTER TABLE runs ADD COLUMN notice_until TEXT", [])?;
    }
    Ok(())
}

fn migration_7_inbox(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS inbox (
             seq INTEGER PRIMARY KEY,
             recipient TEXT NOT NULL,
             corr TEXT NOT NULL,
             project_id TEXT NOT NULL,
             kind TEXT NOT NULL,
             body TEXT NOT NULL,
             created_at TEXT NOT NULL,
             acked_at TEXT,
             attempts INTEGER NOT NULL DEFAULT 0,
             dead_at TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_inbox_pending ON inbox(recipient, acked_at, dead_at, seq);",
    )?;
    Ok(())
}

fn migration_9_runs_session(conn: &Connection) -> Result<()> {
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 && !has_column(conn, "runs", "session_id")? {
        conn.execute("ALTER TABLE runs ADD COLUMN session_id TEXT", [])?;
    }
    Ok(())
}

fn migration_10_runs_follow_up(conn: &Connection) -> Result<()> {
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 && !has_column(conn, "runs", "follow_up_of")? {
        conn.execute("ALTER TABLE runs ADD COLUMN follow_up_of TEXT", [])?;
    }
    Ok(())
}

fn migration_11_runs_handoff(conn: &Connection) -> Result<()> {
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 && !has_column(conn, "runs", "handoff")? {
        conn.execute(
            "ALTER TABLE runs ADD COLUMN handoff INTEGER NOT NULL DEFAULT 0",
            [],
        )?;
    }
    Ok(())
}

fn migration_12_leader_holds(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS leader_holds (
             leader_id TEXT PRIMARY KEY,
             why TEXT NOT NULL,
             set_at TEXT NOT NULL,
             until TEXT NOT NULL
         );",
    )?;
    let runs: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='runs'",
        [],
        |r| r.get(0),
    )?;
    if runs == 1 && !has_column(conn, "runs", "late_reply_at")? {
        conn.execute("ALTER TABLE runs ADD COLUMN late_reply_at TEXT", [])?;
    }
    Ok(())
}

fn migration_8_tasks(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tasks (
             corr TEXT PRIMARY KEY,
             project_id TEXT NOT NULL,
             leader_id TEXT,
             state TEXT NOT NULL,
             created_at TEXT NOT NULL,
             last_delivered_at TEXT,
             last_mail_at TEXT,
             nudged_at TEXT,
             progress_sent_at TEXT,
             changed_at TEXT NOT NULL,
             board_sent_at TEXT
         );
         CREATE TABLE IF NOT EXISTS permission_requests (
             req_id TEXT PRIMARY KEY,
             corr TEXT NOT NULL,
             leader_id TEXT NOT NULL,
             tool TEXT NOT NULL,
             description TEXT NOT NULL,
             seen_at TEXT NOT NULL,
             answered_at TEXT,
             closed_at TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_permission_requests_corr ON permission_requests(corr);",
    )?;
    Ok(())
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        if r.get::<_, String>(1)? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL,
    created_at TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    orchestration_enabled INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS runs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    pane_id TEXT NOT NULL,
    preset_label TEXT,
    task TEXT NOT NULL,
    baseline TEXT NOT NULL,
    marker TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    feature TEXT,
    final_transcript TEXT,
    request_id TEXT,
    caller TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    notice TEXT,
    notice_state TEXT,
    notice_until TEXT
);
CREATE INDEX IF NOT EXISTS idx_runs_project ON runs(project_id, created_at);
"#;

fn row_to_project(r: &rusqlite::Row) -> Project {
    Project {
        id: r.get_unwrap(0),
        name: r.get_unwrap(1),
        root_path: PathBuf::from(r.get_unwrap::<_, String>(2)),
        created_at: r.get_unwrap(3),
        last_seen_at: r.get_unwrap(4),
        orchestration_enabled: r.get_unwrap(5),
    }
}

fn row_to_run(r: &rusqlite::Row) -> Run {
    Run {
        id: r.get_unwrap(0),
        project_id: r.get_unwrap(1),
        pane_id: r.get_unwrap(2),
        preset_label: r.get_unwrap(3),
        task: r.get_unwrap(4),
        baseline: r.get_unwrap(5),
        marker: r.get_unwrap(6),
        status: r.get_unwrap(7),
        created_at: r.get_unwrap(8),
        updated_at: r.get_unwrap(9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Project, Run};

    fn sample_project() -> Project {
        Project {
            id: "p1".into(),
            name: "P1".into(),
            root_path: PathBuf::from("/proj"),
            created_at: "2026-07-15T00:00:00Z".into(),
            last_seen_at: "2026-07-15T00:00:00Z".into(),
            orchestration_enabled: false,
        }
    }

    fn sample_run() -> Run {
        Run {
            id: "r1".into(),
            project_id: "p1".into(),
            pane_id: "pane-1".into(),
            preset_label: Some("claude".into()),
            task: "do the thing".into(),
            baseline: "baseline text".into(),
            marker: "HERDR_DONE_abc123".into(),
            status: "pending".into(),
            created_at: "2026-08-16T00:00:00Z".into(),
            updated_at: "2026-08-16T00:00:00Z".into(),
        }
    }

    fn cost_of(s: &SqliteStore, id: &str) -> Option<f64> {
        s.conn
            .lock()
            .unwrap()
            .query_row("SELECT cost_usd FROM runs WHERE id=?1", [id], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn result_mail_since_compares_times_as_instants_whatever_the_fraction_length() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_inbox_message("wd", "c1", "p1", "result", "b", "2026-10-14T14:00:05Z")
            .unwrap();
        s.insert_inbox_message("wd", "c2", "p1", "result", "b", "2026-10-14T14:00:05.3Z")
            .unwrap();
        assert!(!s.result_mail_since("c1", "2026-10-14T14:00:05.3Z").unwrap());
        assert!(s.result_mail_since("c2", "2026-10-14T14:00:05Z").unwrap());
        assert!(s.result_mail_since("c1", "2026-10-14T14:00:05Z").unwrap());
        assert!(s.result_mail_since("c2", "2026-10-14T14:00:05.3Z").unwrap());
        assert!(s.result_mail_since("c1", "2026-10-14T14:00:04.9Z").unwrap());
        assert!(!s
            .result_mail_since("c2", "2026-10-14T14:00:05.31Z")
            .unwrap());
    }

    #[test]
    fn result_mail_since_probe_sub_millisecond_and_offset_pairs_that_order_correctly() {
        let s = SqliteStore::open_in_memory().unwrap();
        for (corr, mail_at, run_at, reported) in [
            (
                "a2",
                "2026-12-19T01:00:05.1234563Z",
                "2026-12-19T01:00:05.1234560Z",
                true,
            ),
            (
                "a4",
                "2026-12-19T01:00:05.1240001Z",
                "2026-12-19T01:00:05.1239998Z",
                true,
            ),
            (
                "a5",
                "2026-12-19T01:00:05.1233Z",
                "2026-12-19T01:00:05.1236Z",
                false,
            ),
            (
                "a6",
                "2026-12-19T01:00:05.1224560Z",
                "2026-12-19T01:00:05.1234563Z",
                false,
            ),
            (
                "b3",
                "2026-12-19T08:00:05.1234563+07:00",
                "2026-12-19T01:00:05.1234560Z",
                true,
            ),
            (
                "b4",
                "2026-12-19T01:00:05.1234563Z",
                "2026-12-19T08:00:05.1234560+07:00",
                true,
            ),
            (
                "b5",
                "2026-12-19T08:00:05+07:00",
                "2026-12-19T01:00:05.3Z",
                false,
            ),
            (
                "b6",
                "2026-12-19T01:00:05.3Z",
                "2026-12-19T08:00:05+07:00",
                true,
            ),
            (
                "b7",
                "2026-12-19T01:00:05Z",
                "2026-12-19T08:00:05.3+07:00",
                false,
            ),
            (
                "b8",
                "2026-12-19T08:00:05.3+07:00",
                "2026-12-19T01:00:05Z",
                true,
            ),
            (
                "b9",
                "2026-12-19T08:00:05.1234560+07:00",
                "2026-12-19T01:00:05.1234560Z",
                true,
            ),
        ] {
            s.insert_inbox_message("wd", corr, "p1", "result", "b", mail_at)
                .unwrap();
            assert_eq!(
                s.result_mail_since(corr, run_at).unwrap(),
                reported,
                "{corr}: mail {mail_at}, run {run_at}"
            );
        }
    }

    #[test]
    fn result_mail_since_a_mail_under_a_millisecond_before_the_run_is_not_a_report() {
        let s = SqliteStore::open_in_memory().unwrap();
        let mut wrong = Vec::new();
        for (corr, mail_at, run_at) in [
            (
                "a1",
                "2026-12-19T01:00:05.1234560Z",
                "2026-12-19T01:00:05.1234563Z",
            ),
            (
                "a3",
                "2026-12-19T01:00:05.1239998Z",
                "2026-12-19T01:00:05.1240001Z",
            ),
            (
                "b1",
                "2026-12-19T08:00:05.1234560+07:00",
                "2026-12-19T01:00:05.1234563Z",
            ),
            (
                "b2",
                "2026-12-19T01:00:05.1234560Z",
                "2026-12-19T08:00:05.1234563+07:00",
            ),
        ] {
            s.insert_inbox_message("wd", corr, "p1", "result", "b", mail_at)
                .unwrap();
            if s.result_mail_since(corr, run_at).unwrap() {
                wrong.push(format!("{corr}: mail {mail_at}, run {run_at}"));
            }
        }
        assert!(wrong.is_empty(), "read as reported: {wrong:#?}");
    }

    #[test]
    fn a_run_cost_overlapping_a_recorded_window_on_the_same_session_is_never_counted_twice() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for id in ["r1", "r2", "r3", "r4"] {
            s.insert_run(
                &Run {
                    id: id.into(),
                    ..sample_run()
                },
                None,
            )
            .unwrap();
        }
        assert_eq!(
            s.record_run_cost("r1", "pi:a", 100, 200, Some(1.0))
                .unwrap(),
            Some(1.0)
        );
        assert_eq!(
            s.record_run_cost("r2", "pi:a", 150, 250, Some(2.0))
                .unwrap(),
            None
        );
        assert_eq!(
            s.record_run_cost("r3", "pi:b", 150, 250, Some(3.0))
                .unwrap(),
            Some(3.0)
        );
        assert_eq!(
            s.record_run_cost("r4", "pi:a", 201, 300, Some(4.0))
                .unwrap(),
            Some(4.0)
        );
        assert_eq!(
            s.record_run_cost("r1", "pi:a", 100, 200, Some(1.0))
                .unwrap(),
            Some(1.0)
        );
        let costs: Vec<Option<f64>> = ["r1", "r2", "r3", "r4"]
            .iter()
            .map(|id| cost_of(&s, id))
            .collect();
        assert_eq!(costs, [Some(1.0), None, Some(3.0), Some(4.0)]);
    }

    #[test]
    fn the_run_cost_migration_adds_both_columns_once() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE runs (id TEXT PRIMARY KEY);")
            .unwrap();
        migration_30_run_cost(&conn).unwrap();
        migration_30_run_cost(&conn).unwrap();
        assert!(has_column(&conn, "runs", "cost_usd").unwrap());
        assert!(has_column(&conn, "runs", "cost_source").unwrap());
    }

    fn row_count(s: &SqliteStore, sql: &str) -> i64 {
        s.conn
            .lock()
            .unwrap()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
    }

    fn leader_after(s: &SqliteStore, id: &str, request: &str, deps: &[&str]) -> String {
        let run = Run {
            id: id.into(),
            pane_id: "paseo:pending".into(),
            status: "queued".into(),
            ..sample_run()
        };
        let deps: Vec<String> = deps.iter().map(|d| d.to_string()).collect();
        s.insert_leader_run_after(
            &run,
            None,
            Some(request),
            None,
            None,
            false,
            &LeaderRuntime::default(),
            &deps,
        )
        .unwrap()
    }

    #[test]
    fn a_replayed_request_id_writes_no_run_row_and_no_dependency_row() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        leader_after(&s, "run-c", "req-c", &[]);
        assert_eq!(leader_after(&s, "run-b", "req-b", &["run-a"]), "run-b");
        let runs = row_count(&s, "SELECT COUNT(*) FROM runs");
        let deps = row_count(&s, "SELECT COUNT(*) FROM run_deps");
        assert_eq!(deps, 1);
        assert_eq!(
            leader_after(&s, "run-b2", "req-b", &["run-a", "run-c"]),
            "run-b"
        );
        assert_eq!(leader_after(&s, "run-a2", "req-a", &["run-b"]), "run-a");
        assert_eq!(row_count(&s, "SELECT COUNT(*) FROM runs"), runs);
        assert_eq!(row_count(&s, "SELECT COUNT(*) FROM run_deps"), deps);
        let edges: Vec<String> = s
            .run_dependencies("run-b")
            .unwrap()
            .into_iter()
            .map(|d| d.run_id)
            .collect();
        assert_eq!(edges, vec!["run-a"]);
        assert!(s.run_dependencies("run-a").unwrap().is_empty());
    }

    fn verdict_row(digest: &str, verification: &str) -> RunResultRow {
        RunResultRow {
            run_id: Some("run-a".into()),
            request_id: Some("req-a".into()),
            project_id: "p1".into(),
            schema: Some("bee-verdict/1".into()),
            digest: digest.into(),
            raw: "{}".into(),
            verification: verification.into(),
            reasons: "[]".into(),
            bee_claim: None,
            received_at: "2026-12-18T00:00:00Z".into(),
            late: false,
        }
    }

    #[test]
    fn verdicts_order_by_generated_at_and_a_repeated_event_stores_nothing() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        let at = |n: u32| format!("2026-12-18T00:00:{n:02}+00:00");
        assert_eq!(
            s.insert_verdict_result(&verdict_row("d1", "verified"), "e1", &at(10), false)
                .unwrap(),
            VerdictStored::New
        );
        assert_eq!(
            s.insert_verdict_result(&verdict_row("d2", "rejected"), "e2", &at(5), false)
                .unwrap(),
            VerdictStored::Stale
        );
        assert_eq!(
            s.insert_verdict_result(&verdict_row("d3", "rejected"), "e1", &at(20), false)
                .unwrap(),
            VerdictStored::Duplicate
        );
        assert_eq!(s.count_run_results("run-a").unwrap(), 2);
        assert_eq!(s.count_stale_run_results("run-a").unwrap(), 1);
        assert_eq!(
            s.latest_run_result("run-a").unwrap().unwrap().verification,
            "verified"
        );
        assert_eq!(
            s.insert_verdict_result(&verdict_row("d4", "unverified"), "e3", &at(30), false)
                .unwrap(),
            VerdictStored::New
        );
        assert_eq!(
            s.latest_run_result("run-a").unwrap().unwrap().verification,
            "unverified"
        );
    }

    #[test]
    fn a_dependency_and_the_report_read_the_newest_verdict_not_a_stale_one() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        leader_after(&s, "run-b", "req-b", &["run-a"]);
        s.insert_verdict_result(
            &verdict_row("d1", "verified"),
            "e1",
            "2026-12-18T00:00:10Z",
            false,
        )
        .unwrap();
        s.insert_verdict_result(
            &verdict_row("d2", "rejected"),
            "e2",
            "2026-12-18T00:00:01Z",
            false,
        )
        .unwrap();
        let dep = s.run_dependencies("run-b").unwrap().remove(0);
        assert_eq!(dep.verification.as_deref(), Some("verified"));
    }

    #[test]
    fn the_verdict_migration_demotes_legacy_results_and_is_repeatable() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        let mut legacy = verdict_row("d1", "verified");
        legacy.schema = Some("bee.result/v1".into());
        s.insert_run_result(&legacy).unwrap();
        let mut current = verdict_row("d2", "verified");
        current.request_id = Some("req-b".into());
        s.insert_run_result(&current).unwrap();
        {
            let c = s.conn.lock().unwrap();
            migration_29_verdicts(&c).unwrap();
            migration_29_verdicts(&c).unwrap();
        }
        let c = s.conn.lock().unwrap();
        let verification = |digest: &str| -> String {
            c.query_row(
                "SELECT verification FROM run_results WHERE digest=?1",
                params![digest],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(verification("d1"), "unverified");
        assert_eq!(verification("d2"), "verified");
    }

    fn result_row(request: &str, digest: &str, schema: &str, received_at: &str) -> RunResultRow {
        RunResultRow {
            run_id: Some("run-a".into()),
            request_id: Some(request.into()),
            project_id: "p1".into(),
            schema: Some(schema.into()),
            digest: digest.into(),
            raw: "{}".into(),
            verification: "verified".into(),
            reasons: "[]".into(),
            bee_claim: None,
            received_at: received_at.into(),
            late: false,
        }
    }

    #[test]
    fn a_generated_at_past_the_skew_after_receipt_is_stale_and_never_newest() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        let received = "2026-12-19T00:00:00Z";
        let row = |digest: &str| result_row("req-a", digest, "bee-verdict/1", received);
        let future = s
            .insert_verdict_result(&row("d1"), "e1", "2026-12-19T00:05:01Z", false)
            .unwrap();
        assert_eq!(future, VerdictStored::Stale);
        let edge = s
            .insert_verdict_result(&row("d2"), "e2", "2026-12-19T00:05:00Z", false)
            .unwrap();
        assert_eq!(edge, VerdictStored::New);
        let honest = s
            .insert_verdict_result(&row("d3"), "e3", "2026-12-19T00:06:00Z", false)
            .unwrap();
        assert_eq!(honest, VerdictStored::Stale);
        let latest = s.latest_run_result("run-a").unwrap().unwrap();
        assert_eq!(latest.digest, "d2");
    }

    #[test]
    fn the_future_skew_compares_below_a_second() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        let received = "2026-12-18T00:00:00.900Z";
        let row = |digest: &str| result_row("req-a", digest, "bee-verdict/1", received);
        let over = s
            .insert_verdict_result(&row("d1"), "e1", "2026-12-18T00:05:01Z", false)
            .unwrap();
        assert_eq!(over, VerdictStored::Stale);
        let under = s
            .insert_verdict_result(&row("d2"), "e2", "2026-12-18T00:05:00.800Z", false)
            .unwrap();
        assert_eq!(under, VerdictStored::New);
    }

    #[test]
    fn a_legacy_row_after_a_verdict_row_is_stale_and_one_before_it_is_not() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        let at = "2026-12-19T00:00:00Z";
        let first = s
            .insert_legacy_result(&result_row("req-a", "l1", "bee.result/v1", at))
            .unwrap();
        assert_eq!(first, VerdictStored::New);
        s.insert_verdict_result(
            &result_row("req-a", "v1", "bee-verdict/1", at),
            "e1",
            "2026-12-19T00:00:01Z",
            false,
        )
        .unwrap();
        let after = s
            .insert_legacy_result(&result_row("req-a", "l2", "bee.result/v1", at))
            .unwrap();
        assert_eq!(after, VerdictStored::Stale);
        assert_eq!(s.latest_run_result("run-a").unwrap().unwrap().digest, "v1");
        let other = s
            .insert_legacy_result(&result_row("req-z", "l3", "bee.result/v1", at))
            .unwrap();
        assert_eq!(other, VerdictStored::New);
    }

    #[test]
    fn a_run_request_body_round_trips_and_defaults_to_none() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        assert_eq!(s.run_request_body("run-a").unwrap(), None);
        s.set_run_request_body("run-a", "{\"x\":1}").unwrap();
        assert_eq!(
            s.run_request_body("run-a").unwrap().as_deref(),
            Some("{\"x\":1}")
        );
    }

    #[test]
    fn a_dependency_reads_its_run_state_and_latest_verification() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        leader_after(&s, "run-a", "req-a", &[]);
        leader_after(&s, "run-b", "req-b", &["run-a"]);
        let dep = s.run_dependencies("run-b").unwrap().remove(0);
        assert_eq!(dep.status.as_deref(), Some("queued"));
        assert_eq!(dep.verification, None);
        for (n, verdict) in ["rejected", "verified"].into_iter().enumerate() {
            s.insert_run_result(&RunResultRow {
                run_id: Some("run-a".into()),
                request_id: Some("req-a".into()),
                project_id: "p1".into(),
                schema: Some("bee.result/v1".into()),
                digest: format!("d{n}"),
                raw: "{}".into(),
                verification: verdict.into(),
                reasons: "[]".into(),
                bee_claim: None,
                received_at: "2026-12-18T00:00:00Z".into(),
                late: false,
            })
            .unwrap();
        }
        let dep = s.run_dependencies("run-b").unwrap().remove(0);
        assert_eq!(dep.verification.as_deref(), Some("verified"));
    }

    #[test]
    fn a_fresh_database_is_stamped_with_the_current_version_and_has_no_file_tables() {
        let s = SqliteStore::open_in_memory().unwrap();
        let c = s.conn.lock().unwrap();
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(file_store_tables(&c), 0);
    }

    fn file_store_tables(c: &Connection) -> i64 {
        c.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('files','links','files_fts')",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn migration_14_drops_the_file_tables_and_keeps_projects_and_runs() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run(&sample_run(), Some("feat")).unwrap();
        let c = s.conn.lock().unwrap();
        c.execute_batch(
            "CREATE TABLE files (
                 project_id TEXT NOT NULL,
                 rel_path TEXT NOT NULL,
                 abs_path TEXT NOT NULL,
                 title TEXT NOT NULL,
                 size_bytes INTEGER NOT NULL,
                 modified_at TEXT NOT NULL,
                 path_hash TEXT NOT NULL DEFAULT '',
                 content_hash TEXT NOT NULL DEFAULT '',
                 PRIMARY KEY(project_id, rel_path)
             );
             CREATE INDEX idx_files_project ON files(project_id);
             CREATE INDEX idx_files_hash ON files(path_hash);
             CREATE TABLE links (
                 project_id TEXT NOT NULL,
                 source_rel TEXT NOT NULL,
                 target_rel TEXT NOT NULL,
                 PRIMARY KEY(project_id, source_rel, target_rel)
             );
             CREATE INDEX idx_links_target ON links(project_id, target_rel);
             CREATE VIRTUAL TABLE files_fts USING fts5(
                 project_id UNINDEXED, rel_path UNINDEXED, title, content
             );
             INSERT INTO files(project_id,rel_path,abs_path,title,size_bytes,modified_at)
                 VALUES('p1','a.md','/proj/a.md','A',1,'t');
             INSERT INTO links VALUES('p1','a.md','b.md');
             INSERT INTO files_fts(project_id,rel_path,title,content)
                 VALUES('p1','a.md','A','body');
             PRAGMA user_version = 13;",
        )
        .unwrap();
        assert_eq!(file_store_tables(&c), 3);

        migrate(&c).unwrap();

        let leftovers: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'files%' OR name LIKE 'links%' OR name LIKE 'idx_files%' OR name LIKE 'idx_links%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftovers, 0);
        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let projects: i64 = c
            .query_row("SELECT COUNT(*) FROM projects WHERE id='p1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let runs: i64 = c
            .query_row("SELECT COUNT(*) FROM runs WHERE id='r1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!((projects, runs), (1, 1));
    }

    #[test]
    fn run_roundtrips_through_insert_get_list() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let run = sample_run();
        s.insert_run(&run, None).unwrap();

        let got = s.get_run("r1").unwrap().unwrap();
        assert_eq!(got.id, run.id);
        assert_eq!(got.project_id, run.project_id);
        assert_eq!(got.pane_id, run.pane_id);
        assert_eq!(got.preset_label, run.preset_label);
        assert_eq!(got.task, run.task);
        assert_eq!(got.baseline, run.baseline);
        assert_eq!(got.marker, run.marker);
        assert_eq!(got.status, run.status);
        assert_eq!(got.created_at, run.created_at);
        assert_eq!(got.updated_at, run.updated_at);

        let listed = s.list_runs("p1", 10).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "r1");
    }

    #[test]
    fn list_runs_respects_project_scope_and_limit() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let mut other = sample_project();
        other.id = "p2".into();
        s.upsert_project(&other).unwrap();

        for i in 0..3 {
            let mut r = sample_run();
            r.id = format!("r{i}");
            r.created_at = format!("2026-08-16T00:0{i}:00Z");
            s.insert_run(&r, None).unwrap();
        }
        let mut other_run = sample_run();
        other_run.id = "r-other".into();
        other_run.project_id = "p2".into();
        s.insert_run(&other_run, None).unwrap();

        assert_eq!(s.list_runs("p1", 10).unwrap().len(), 3);
        assert_eq!(s.list_runs("p1", 2).unwrap().len(), 2);
        assert_eq!(s.list_runs("p2", 10).unwrap().len(), 1);
    }

    #[test]
    fn update_run_status_bumps_status_and_timestamp_and_can_replace_baseline_marker() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run(&sample_run(), None).unwrap();

        s.update_run_status(
            "r1",
            "working",
            "2026-08-16T00:05:00Z",
            None,
            None,
            "test",
            None,
        )
        .unwrap();
        let got = s.get_run("r1").unwrap().unwrap();
        assert_eq!(got.status, "working");
        assert_eq!(got.updated_at, "2026-08-16T00:05:00Z");
        // Not passed — baseline/marker survive untouched.
        assert_eq!(got.baseline, "baseline text");
        assert_eq!(got.marker, "HERDR_DONE_abc123");

        s.update_run_status(
            "r1",
            "pending",
            "2026-08-16T00:10:00Z",
            Some("new baseline"),
            Some("HERDR_DONE_xyz789"),
            "test",
            None,
        )
        .unwrap();
        let got = s.get_run("r1").unwrap().unwrap();
        assert_eq!(got.baseline, "new baseline");
        assert_eq!(got.marker, "HERDR_DONE_xyz789");
    }

    /// board-run-actions D3: a run remembers which feature it was started
    /// for, and the lock's own query reads exactly the rows that still hold
    /// it — this feature's `working` rows and nothing else. A run for
    /// another feature, a finished run, and a featureless (MCP) run all fail
    /// to lock, which is the whole point of filtering here rather than in
    /// the caller.
    #[test]
    fn a_runs_feature_round_trips_and_only_working_rows_hold_the_lock() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();

        let mut working = sample_run();
        working.id = "r-working".into();
        working.status = "working".into();
        s.insert_run(&working, Some("board-run-actions")).unwrap();

        let mut done = sample_run();
        done.id = "r-done".into();
        done.status = "done".into();
        s.insert_run(&done, Some("board-run-actions")).unwrap();

        let mut other = sample_run();
        other.id = "r-other-feature".into();
        other.status = "working".into();
        s.insert_run(&other, Some("something-else")).unwrap();

        let mut featureless = sample_run();
        featureless.id = "r-mcp".into();
        featureless.status = "working".into();
        s.insert_run(&featureless, None).unwrap();

        assert_eq!(
            s.run_feature("r-working").unwrap().as_deref(),
            Some("board-run-actions"),
            "the feature a run was started for must survive the round trip"
        );
        assert_eq!(
            s.run_feature("r-mcp").unwrap(),
            None,
            "a run started with no feature reads back with none"
        );

        let live = s
            .list_live_runs_for_feature("p1", "board-run-actions")
            .unwrap();
        assert_eq!(
            live.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r-working"],
            "only this feature's still-working run holds the lock: {live:?}"
        );
        assert!(
            s.list_live_runs_for_feature("p2", "board-run-actions")
                .unwrap()
                .is_empty(),
            "the lock is per project as well as per feature"
        );
    }

    /// board-run-reaper D1: the reaper's sweep list is every `working` run
    /// waggledance itself spawned, in every project. The four rows this test
    /// keeps out are the whole contract — a finished run, a reaped (`lost`)
    /// run, and a run in a pane the user already owned (NULL
    /// `preset_label`, the same guard `finish` reads before closing
    /// anything) must never reach a sweep, while a second project's working
    /// run must.
    #[test]
    fn the_sweep_list_is_every_waggledance_spawned_working_run_in_every_project() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();

        let mut working = sample_run();
        working.id = "r-working".into();
        working.status = "working".into();
        working.created_at = "2026-08-16T00:00:00Z".into();
        s.insert_run(&working, Some("board-run-reaper")).unwrap();

        // Another project entirely, and newer — the sweep is project-blind
        // and newest-first.
        let mut other_project = sample_run();
        other_project.id = "r-other-project".into();
        other_project.project_id = "p2".into();
        other_project.status = "working".into();
        other_project.created_at = "2026-08-17T00:00:00Z".into();
        s.insert_run(&other_project, None).unwrap();

        let mut done = sample_run();
        done.id = "r-done".into();
        done.status = "done".into();
        s.insert_run(&done, Some("board-run-reaper")).unwrap();

        let mut lost = sample_run();
        lost.id = "r-lost".into();
        lost.status = "lost".into();
        s.insert_run(&lost, Some("board-run-reaper")).unwrap();

        // Dispatched into a pane the user already owned: no preset label,
        // so nothing waggledance spawned, so not the reaper's business.
        let mut borrowed = sample_run();
        borrowed.id = "r-borrowed-pane".into();
        borrowed.status = "working".into();
        borrowed.preset_label = None;
        s.insert_run(&borrowed, Some("board-run-reaper")).unwrap();

        let sweep = s.list_unattended_working_runs().unwrap();
        assert_eq!(
            sweep.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r-other-project", "r-working"],
            "only preset-labeled working rows, newest first: {sweep:?}"
        );

        // And a run the reaper caps leaves the list on the next sweep.
        s.update_run_status(
            "r-working",
            "lost",
            "2026-08-18T00:00:00Z",
            None,
            None,
            "test",
            None,
        )
        .unwrap();
        let sweep = s.list_unattended_working_runs().unwrap();
        assert_eq!(
            sweep.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r-other-project"],
            "a reaped run is not swept twice: {sweep:?}"
        );
    }

    #[test]
    fn working_paseo_runs_are_listed_apart_from_the_herdr_sweep() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for (id, pane, status) in [
            ("r-paseo", "paseo:agent-1", "working"),
            ("r-paseo-done", "paseo:agent-2", "done"),
            ("r-herdr", "w1:p1", "working"),
        ] {
            let mut run = sample_run();
            run.id = id.into();
            run.pane_id = pane.into();
            run.status = status.into();
            run.preset_label = None;
            s.insert_run(&run, None).unwrap();
        }
        let paseo = s.list_working_paseo_runs().unwrap();
        assert_eq!(
            paseo.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r-paseo"]
        );
        assert!(s.list_unattended_working_runs().unwrap().is_empty());
    }

    #[test]
    fn leader_waits_are_blocked_paseo_runs_and_only_recent_lost_ones() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for (id, pane, status, updated_at) in [
            (
                "r-blocked",
                "paseo:agent-1",
                "blocked",
                "2026-10-16T09:00:00Z",
            ),
            (
                "r-lost-inside",
                "paseo:agent-2",
                "lost",
                "2026-10-16T10:30:00Z",
            ),
            (
                "r-lost-outside",
                "paseo:agent-3",
                "lost",
                "2026-10-16T08:00:00Z",
            ),
            (
                "r-working",
                "paseo:agent-4",
                "working",
                "2026-10-16T10:40:00Z",
            ),
            (
                "r-herdr-blocked",
                "w1:p1",
                "blocked",
                "2026-10-16T10:40:00Z",
            ),
        ] {
            let mut run = sample_run();
            run.id = id.into();
            run.pane_id = pane.into();
            run.status = status.into();
            run.updated_at = updated_at.into();
            s.insert_run(&run, None).unwrap();
        }
        let waits = s.list_leader_waits("2026-10-16T10:00:00Z").unwrap();
        assert_eq!(
            waits.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["r-lost-inside", "r-blocked"],
            "blocked always counts, lost only inside the window, and neither a working nor a \
             herdr-pane run is a leader wait: {waits:?}"
        );
    }

    /// A database whose `runs` table predates the `feature` column: SCHEMA's
    /// `CREATE TABLE IF NOT EXISTS` leaves it exactly as it was, so the
    /// migration step is the only thing that can add the column. The old row
    /// survives and reads back with no feature, which is true — it was never
    /// a board run.
    #[test]
    fn migrate_adds_the_runs_feature_column_to_an_older_database() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 pane_id TEXT NOT NULL,
                 preset_label TEXT,
                 task TEXT NOT NULL,
                 baseline TEXT NOT NULL,
                 marker TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             INSERT INTO runs VALUES('r-old','p1','pane-1',NULL,'t','','m','working','t','t');",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            let version: i64 = c
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(version, SCHEMA_VERSION);
            assert!(
                has_column(&c, "runs", "feature").unwrap(),
                "the migration must add the column an older build never had"
            );
        }

        assert_eq!(
            s.get_run("r-old").unwrap().unwrap().status,
            "working",
            "the legacy row survives the migration"
        );
        assert_eq!(s.run_feature("r-old").unwrap(), None);
        assert!(
            s.list_live_runs_for_feature("p1", "anything")
                .unwrap()
                .is_empty(),
            "a legacy run locks no feature"
        );

        let mut fresh = sample_run();
        fresh.id = "r-new".into();
        fresh.project_id = "p1".into();
        fresh.status = "working".into();
        s.insert_run(&fresh, Some("feat-x")).unwrap();
        assert_eq!(
            s.list_live_runs_for_feature("p1", "feat-x").unwrap().len(),
            1,
            "the migrated database takes a feature-carrying run"
        );
    }

    /// dispatch-submit-and-reclaim P2-4: the transcript a run finished with
    /// is stored on its own row, so the answer survives the pane. A run
    /// still working has none — that is what makes a non-NULL column mean
    /// "over".
    #[test]
    fn a_runs_final_transcript_round_trips_and_is_empty_until_it_finishes() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run(&sample_run(), None).unwrap();

        assert_eq!(
            s.run_final_transcript("r1").unwrap(),
            None,
            "a run that has not finished carries no final transcript"
        );
        assert_eq!(
            s.run_final_transcript("r-unknown").unwrap(),
            None,
            "an unknown run reads back the same honest none"
        );

        s.set_run_final_transcript("r1", "the last delta\nHERDR_DONE_abc123")
            .unwrap();
        assert_eq!(
            s.run_final_transcript("r1").unwrap().as_deref(),
            Some("the last delta\nHERDR_DONE_abc123"),
            "the transcript a run ended with must survive the round trip"
        );
        assert_eq!(
            s.get_run("r1").unwrap().unwrap().status,
            "pending",
            "writing the transcript touches no other column"
        );
    }

    /// A database whose `runs` table predates `final_transcript`: as with
    /// `feature`, only the migration can add it, and running the migration
    /// twice (a second open of the same file) must stay a no-op.
    #[test]
    fn migrate_adds_the_runs_final_transcript_column_and_is_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 pane_id TEXT NOT NULL,
                 preset_label TEXT,
                 task TEXT NOT NULL,
                 baseline TEXT NOT NULL,
                 marker TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             INSERT INTO runs VALUES('r-old','p1','pane-1',NULL,'t','','m','done','t','t');",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            assert!(
                has_column(&c, "runs", "final_transcript").unwrap(),
                "the migration must add the column an older build never had"
            );
            // A second open runs `migrate` again against the same database.
            // `has_column` guards the ALTER, and `user_version` already
            // stands at the target, so the step must not error or double-add.
            super::migrate(&c).unwrap();
            super::migration_4_runs_final_transcript(&c)
                .expect("re-running the step against a migrated database is a no-op");
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
        }

        assert_eq!(
            s.run_final_transcript("r-old").unwrap(),
            None,
            "a row written before the column existed has no stored transcript"
        );
        s.set_run_final_transcript("r-old", "recovered").unwrap();
        assert_eq!(
            s.run_final_transcript("r-old").unwrap().as_deref(),
            Some("recovered"),
            "the migrated column is writable"
        );
    }

    fn queued_leader_run(id: &str, project_id: &str, created_at: &str) -> Run {
        let mut run = sample_run();
        run.id = id.into();
        run.project_id = project_id.into();
        run.pane_id = "paseo:pending".into();
        run.preset_label = None;
        run.status = "queued".into();
        run.created_at = created_at.into();
        run
    }

    #[test]
    fn migrate_adds_the_runs_request_columns_to_a_v4_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 pane_id TEXT NOT NULL,
                 preset_label TEXT,
                 task TEXT NOT NULL,
                 baseline TEXT NOT NULL,
                 marker TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 feature TEXT,
                 final_transcript TEXT
             );
             INSERT INTO runs VALUES('r-old','p1','paseo:a1',NULL,'t','','m','done','t','t',NULL,'fin');
             PRAGMA user_version = 4;",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            for column in ["request_id", "caller", "attempts"] {
                assert!(has_column(&c, "runs", column).unwrap(), "{column}");
            }
            super::migrate(&c).unwrap();
            super::migration_5_runs_request(&c).unwrap();
        }
        assert_eq!(s.get_run("r-old").unwrap().unwrap().status, "done");
        assert_eq!(
            s.run_final_transcript("r-old").unwrap().as_deref(),
            Some("fin")
        );
        assert_eq!(s.run_attempts("r-old").unwrap(), Some(0));
        assert_eq!(s.run_caller("r-old").unwrap(), None);
    }

    #[test]
    fn migrate_adds_the_runs_notice_columns_to_a_v5_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 pane_id TEXT NOT NULL,
                 preset_label TEXT,
                 task TEXT NOT NULL,
                 baseline TEXT NOT NULL,
                 marker TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 feature TEXT,
                 final_transcript TEXT,
                 request_id TEXT,
                 caller TEXT,
                 attempts INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO runs VALUES('r-old','p1','paseo:a1',NULL,'t','','m','done','t','t',NULL,'fin','req-1','caller',0);
             PRAGMA user_version = 5;",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            for column in ["notice", "notice_state", "notice_until"] {
                assert!(has_column(&c, "runs", column).unwrap(), "{column}");
            }
            super::migrate(&c).unwrap();
            super::migration_6_runs_notice(&c).unwrap();
        }
        assert_eq!(s.get_run("r-old").unwrap().unwrap().status, "done");
        assert_eq!(s.run_caller("r-old").unwrap().as_deref(), Some("caller"));
        assert!(
            s.pending_notices().unwrap().is_empty(),
            "a row written before the columns existed owes no notice"
        );
    }

    #[test]
    fn a_finished_run_keeps_its_caller_notice_until_it_is_sent_or_dropped() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run_with_request(&sample_run(), None, None, Some("caller"))
            .unwrap();

        assert!(s.pending_notices().unwrap().is_empty());
        s.finish_run(
            "r1",
            "done",
            "2026-10-16T11:00:00Z",
            Some("the reply"),
            Some(("notice one", "2026-10-16T12:00:00Z")),
            "test",
            None,
        )
        .unwrap();

        let run = s.get_run("r1").unwrap().unwrap();
        assert_eq!(run.status, "done");
        assert_eq!(run.updated_at, "2026-10-16T11:00:00Z");
        assert_eq!(
            s.run_final_transcript("r1").unwrap().as_deref(),
            Some("the reply")
        );
        assert_eq!(
            s.pending_notices().unwrap(),
            vec![(
                "r1".to_string(),
                "caller".to_string(),
                "notice one".to_string(),
                "2026-10-16T12:00:00Z".to_string()
            )]
        );

        s.set_notice_state("r1", "sent").unwrap();
        assert!(s.pending_notices().unwrap().is_empty());

        s.set_notice_state("r1", "pending").unwrap();
        s.finish_run(
            "r1",
            "done",
            "2026-10-16T11:05:00Z",
            None,
            Some(("notice two", "2026-10-16T12:00:00Z")),
            "test",
            None,
        )
        .unwrap();
        assert_eq!(
            s.pending_notices()
                .unwrap()
                .iter()
                .map(|n| n.2.as_str())
                .collect::<Vec<_>>(),
            vec!["notice two"],
            "a newer notice replaces the one still pending for the same run"
        );
        assert_eq!(
            s.run_final_transcript("r1").unwrap().as_deref(),
            Some("the reply"),
            "a finish with no transcript leaves the stored one alone"
        );
    }

    #[test]
    fn a_follow_up_run_stores_its_link_and_reads_its_chain_and_family() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let root = queued_leader_run("r-root", "p1", "2026-08-16T00:00:00Z");
        s.insert_follow_up_run(&root, None, Some("req-root"), None, None, false)
            .unwrap();
        let first = queued_leader_run("r-f1", "p1", "2026-08-16T00:00:01Z");
        s.insert_follow_up_run(&first, None, None, None, Some("r-root"), false)
            .unwrap();
        let second = queued_leader_run("r-f2", "p1", "2026-08-16T00:00:02Z");
        s.insert_follow_up_run(&second, None, None, None, Some("r-f1"), false)
            .unwrap();
        let sibling = queued_leader_run("r-f3", "p1", "2026-08-16T00:00:03Z");
        s.insert_follow_up_run(&sibling, None, None, None, Some("r-root"), false)
            .unwrap();
        let stranger = queued_leader_run("r-x", "p1", "2026-08-16T00:00:04Z");
        s.insert_follow_up_run(&stranger, None, None, None, None, false)
            .unwrap();

        assert_eq!(s.run_follow_up_of("r-f2").unwrap().as_deref(), Some("r-f1"));
        assert_eq!(s.run_follow_up_of("r-root").unwrap(), None);
        assert_eq!(
            s.run_request_id("r-root").unwrap().as_deref(),
            Some("req-root")
        );
        let chain: Vec<String> = s
            .follow_up_chain("r-f2")
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(chain, ["r-root", "r-f1", "r-f2"]);
        let family: Vec<String> = s
            .follow_up_family("r-root")
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(family, ["r-root", "r-f1", "r-f2", "r-f3"]);
    }

    #[test]
    fn leader_runs_lists_the_runs_on_one_pane_newest_first() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for (id, at, pane) in [
            ("r-1", "2026-08-16T00:00:00Z", "paseo:lead-a"),
            ("r-2", "2026-08-16T00:00:01Z", "paseo:lead-b"),
            ("r-3", "2026-08-16T00:00:02Z", "paseo:lead-a"),
        ] {
            let mut run = queued_leader_run(id, "p1", at);
            run.pane_id = pane.into();
            let follow = (id == "r-3").then_some("r-1");
            s.insert_follow_up_run(&run, None, Some(&format!("req-{id}")), None, follow, false)
                .unwrap();
        }
        let runs = s.leader_runs("p1", "paseo:lead-a", 5).unwrap();
        let rows: Vec<(&str, Option<&str>, Option<&str>)> = runs
            .iter()
            .map(|l| {
                (
                    l.run.id.as_str(),
                    l.request_id.as_deref(),
                    l.follow_up_of.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("r-3", Some("req-r-3"), Some("r-1")),
                ("r-1", Some("req-r-1"), None)
            ]
        );
        assert_eq!(s.leader_runs("p1", "paseo:lead-a", 1).unwrap().len(), 1);
    }

    #[test]
    fn handoff_flag_round_trips_and_runs_on_pane_lists_across_projects() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for (id, at, handoff, of) in [
            ("h-root", "2026-08-16T00:00:00Z", false, None),
            ("h-hand", "2026-08-16T00:00:01Z", true, Some("h-root")),
        ] {
            let mut run = sample_run();
            run.id = id.into();
            run.pane_id = "paseo:lead-a".into();
            run.created_at = at.into();
            s.insert_follow_up_run(&run, None, None, None, of, handoff)
                .unwrap();
        }
        assert!(!s.run_is_handoff("h-root").unwrap());
        assert!(s.run_is_handoff("h-hand").unwrap());
        assert_eq!(
            s.family_handoffs("h-root").unwrap(),
            HashSet::from(["h-hand".to_string()])
        );
        let ids: Vec<String> = s
            .runs_on_pane("paseo:lead-a")
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, ["h-hand", "h-root"]);
    }

    fn intake_item(key: &str, verdict: IntakeVerdict, title: &str) -> IntakeItem {
        IntakeItem {
            key: key.into(),
            source: "comment".into(),
            item_id: key.trim_start_matches("comment-").into(),
            title: title.into(),
            url: "https://example.test/x".into(),
            project: Some("p1".into()),
            confidence: 0.9,
            reason: "why".into(),
            verdict,
            run_id: None,
            notified: false,
            first_seen: "2026-11-12T00:00:00Z".into(),
        }
    }

    #[test]
    fn migrate_adds_the_intake_ledger_to_a_v14_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, task TEXT NOT NULL);
             INSERT INTO runs(id, project_id, task) VALUES ('r-old', 'p1', 'old task');
             PRAGMA user_version = 14;",
        )
        .unwrap();
        super::migrate(&conn).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let runs: i64 = conn
            .query_row("SELECT count(*) FROM runs", [], |r| r.get(0))
            .unwrap();
        let items: i64 = conn
            .query_row("SELECT count(*) FROM intake_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!((runs, items), (1, 0));
    }

    #[test]
    fn upkeep_ticks_and_dispatches_upsert_per_project_and_kind() {
        let s = SqliteStore::open_in_memory().unwrap();
        let tick = |at: &str, outcome: &str| UpkeepTick {
            project_id: "p_1%".into(),
            ticked_at: at.into(),
            outcome: outcome.into(),
            detail: String::new(),
        };
        s.upsert_upkeep_tick(&tick("2026-11-22T10:00:00Z", "skipped"))
            .unwrap();
        s.upsert_upkeep_tick(&tick("2026-11-22T11:00:00Z", "dispatched"))
            .unwrap();
        let ticks = s.list_upkeep_ticks().unwrap();
        assert_eq!(ticks.len(), 1);
        assert_eq!(ticks[0].outcome, "dispatched");
        let dispatch = |kind: &str, run: &str| UpkeepDispatch {
            project_id: "p_1%".into(),
            kind: kind.into(),
            request_id: format!("upkeep-{kind}"),
            run_id: run.into(),
            dispatched_at: "2026-11-22T10:00:00Z".into(),
        };
        s.upsert_upkeep_dispatch(&dispatch("curator", "r1"))
            .unwrap();
        s.upsert_upkeep_dispatch(&dispatch("other", "r2")).unwrap();
        s.upsert_upkeep_dispatch(&dispatch("curator", "r3"))
            .unwrap();
        let rows = s.list_upkeep_dispatches().unwrap();
        let pairs: Vec<(&str, &str)> = rows
            .iter()
            .map(|d| (d.kind.as_str(), d.run_id.as_str()))
            .collect();
        assert_eq!(pairs, [("curator", "r3"), ("other", "r2")]);
    }

    #[test]
    fn insert_intake_item_keeps_the_first_row_and_reports_the_repeat() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s
            .insert_intake_item(&intake_item("comment-1", IntakeVerdict::Held, "first"))
            .unwrap());
        assert!(!s
            .insert_intake_item(&intake_item(
                "comment-1",
                IntakeVerdict::Dispatched,
                "second"
            ))
            .unwrap());
        let held = s.list_intake_items(IntakeVerdict::Held).unwrap();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].title, "first");
        assert!(s
            .list_intake_items(IntakeVerdict::Dispatched)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn list_intake_items_filters_by_verdict_and_notified_sticks() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_intake_item(&intake_item("comment-1", IntakeVerdict::Held, "a"))
            .unwrap();
        s.insert_intake_item(&intake_item("comment-2", IntakeVerdict::Dispatched, "b"))
            .unwrap();
        s.insert_intake_item(&intake_item("comment-3", IntakeVerdict::Held, "c"))
            .unwrap();
        s.mark_intake_notified(&["comment-1".to_string()]).unwrap();
        let held = s.list_intake_items(IntakeVerdict::Held).unwrap();
        let keys: Vec<_> = held.iter().map(|i| (i.key.as_str(), i.notified)).collect();
        assert_eq!(keys, [("comment-1", true), ("comment-3", false)]);
        assert_eq!(
            s.list_intake_items(IntakeVerdict::Dispatched)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn migrate_adds_the_handoff_column_to_a_v10_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, task TEXT NOT NULL);
             INSERT INTO runs(id, project_id, task) VALUES ('r-old', 'p1', 'old task');
             PRAGMA user_version = 10;",
        )
        .unwrap();
        super::migrate(&conn).unwrap();
        let handoff: i64 = conn
            .query_row("SELECT handoff FROM runs WHERE id='r-old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(handoff, 0);
    }

    #[test]
    fn migrate_adds_the_leader_runtime_columns_to_a_v17_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, task TEXT NOT NULL);
             INSERT INTO runs(id, project_id, task) VALUES ('r-old', 'p1', 'old task');
             PRAGMA user_version = 17;",
        )
        .unwrap();
        super::migrate(&conn).unwrap();
        super::migrate(&conn).unwrap();
        for col in ["leader_provider", "leader_mode", "leader_thinking"] {
            assert!(has_column(&conn, "runs", col).unwrap());
        }
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let row: (Option<String>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT leader_provider, leader_mode, leader_thinking FROM runs WHERE id='r-old'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, (None, None, None));
    }

    #[test]
    fn leader_runtime_round_trips() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let r1 = queued_leader_run("r-rt-1", "p1", "2026-01-01T00:00:00Z");
        let rt1 = LeaderRuntime {
            provider: Some("antigravity/gemini-4-hydrogen".into()),
            mode: Some("full-access".into()),
            thinking: Some("high".into()),
        };
        s.insert_leader_run(&r1, None, None, None, None, false, &rt1)
            .unwrap();
        assert_eq!(s.run_leader_runtime("r-rt-1").unwrap(), rt1);

        let r2 = queued_leader_run("r-rt-2", "p1", "2026-01-01T00:00:01Z");
        let rt2 = LeaderRuntime {
            provider: Some("codex".into()),
            mode: None,
            thinking: None,
        };
        s.insert_leader_run(&r2, None, None, None, None, false, &rt2)
            .unwrap();
        assert_eq!(s.run_leader_runtime("r-rt-2").unwrap(), rt2);
        assert_eq!(
            s.run_leader_runtime("missing").unwrap(),
            LeaderRuntime::default()
        );
    }

    #[test]
    fn migration_12_adds_leader_holds_and_late_reply_at_keeping_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, task TEXT NOT NULL);
             INSERT INTO runs(id, project_id, task) VALUES ('r-old', 'p1', 'old task');
             PRAGMA user_version = 11;",
        )
        .unwrap();
        super::migrate(&conn).unwrap();
        super::migrate(&conn).unwrap();
        assert!(has_column(&conn, "runs", "late_reply_at").unwrap());
        assert!(has_column(&conn, "leader_holds", "until").unwrap());
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: i64 = conn
            .query_row("SELECT count(*) FROM runs WHERE id='r-old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept, 1);
    }

    #[test]
    fn migrate_adds_the_follow_up_column_to_a_v9_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, project_id TEXT NOT NULL, task TEXT NOT NULL);
             INSERT INTO runs(id, project_id, task) VALUES ('r-old', 'p1', 'old task');
             PRAGMA user_version = 9;",
        )
        .unwrap();
        super::migrate(&conn).unwrap();
        assert!(has_column(&conn, "runs", "follow_up_of").unwrap());
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let kept: Option<String> = conn
            .query_row("SELECT follow_up_of FROM runs WHERE id='r-old'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept, None);
    }

    #[test]
    fn runs_with_one_request_id_insert_once_per_project() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let first = queued_leader_run("r-a", "p1", "2026-08-16T00:00:00Z");
        assert_eq!(
            s.insert_run_with_request(&first, None, Some("req-1"), Some("agent-x"))
                .unwrap(),
            "r-a"
        );
        let repeat = queued_leader_run("r-b", "p1", "2026-08-16T00:00:01Z");
        assert_eq!(
            s.insert_run_with_request(&repeat, None, Some("req-1"), None)
                .unwrap(),
            "r-a"
        );
        assert!(s.get_run("r-b").unwrap().is_none());
        assert_eq!(s.run_by_request("p1", "req-1").unwrap().unwrap().id, "r-a");
        assert_eq!(s.run_caller("r-a").unwrap().as_deref(), Some("agent-x"));

        let other = queued_leader_run("r-c", "p2", "2026-08-16T00:00:02Z");
        assert_eq!(
            s.insert_run_with_request(&other, None, Some("req-1"), None)
                .unwrap(),
            "r-c"
        );
        assert!(s.run_by_request("p1", "req-missing").unwrap().is_none());

        let mut plain = sample_run();
        plain.id = "r-d".into();
        s.insert_run(&plain, None).unwrap();
        plain.id = "r-e".into();
        s.insert_run(&plain, None).unwrap();
        assert!(s.insert_run(&plain, None).is_err());
        s.set_run_request("r-d", "req-2").unwrap();
        assert_eq!(
            s.run_by_request(&plain.project_id, "req-2")
                .unwrap()
                .unwrap()
                .id,
            "r-d"
        );
    }

    #[test]
    fn a_run_that_waits_its_turn_leaves_no_transition_and_a_sent_one_stays_working() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let run = queued_leader_run("r-w", "p1", "2026-08-16T00:00:00Z");
        s.insert_run(&run, None).unwrap();
        for _ in 0..3 {
            assert!(s.claim_queued_run("r-w").unwrap());
            assert!(s.run_claimed_unsent("r-w").unwrap());
            assert!(s.unclaim_run("r-w", "2026-08-16T00:00:09Z").unwrap());
        }
        assert!(s.run_transitions("r-w").unwrap().is_empty());
        assert!(s.claim_queued_run("r-w").unwrap());
        assert_eq!(s.list_claimed_unsent_runs().unwrap(), vec!["r-w"]);
        s.mark_run_sending("r-w").unwrap();
        assert!(!s.run_claimed_unsent("r-w").unwrap());
        assert!(!s.unclaim_run("r-w", "2026-08-16T00:00:10Z").unwrap());
        assert!(s.list_claimed_unsent_runs().unwrap().is_empty());
        assert_eq!(s.get_run("r-w").unwrap().unwrap().status, "working");
    }

    #[test]
    fn queued_paseo_runs_claim_once_and_requeue_with_an_attempt() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        for run in [
            queued_leader_run("r-late", "p1", "2026-08-16T00:00:02Z"),
            queued_leader_run("r-early", "p1", "2026-08-16T00:00:01Z"),
            queued_leader_run("r-p2", "p2", "2026-08-16T00:00:03Z"),
        ] {
            s.insert_run(&run, None).unwrap();
        }
        let mut herdr = queued_leader_run("r-herdr", "p1", "2026-08-16T00:00:00Z");
        herdr.pane_id = "w1:p1".into();
        s.insert_run(&herdr, None).unwrap();

        assert_eq!(
            s.list_queued_paseo_runs("p1")
                .unwrap()
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            vec!["r-early", "r-late"]
        );
        assert_eq!(
            s.list_projects_with_queued_paseo_runs().unwrap(),
            vec!["p1".to_string(), "p2".to_string()]
        );

        assert!(s.claim_queued_run("r-early").unwrap());
        assert!(!s.claim_queued_run("r-early").unwrap());
        let claimed = s.get_run("r-early").unwrap().unwrap();
        assert_eq!(claimed.status, "working");
        assert_eq!(claimed.pane_id, "paseo:pending");

        s.set_run_pane("r-early", "paseo:agent-1").unwrap();
        s.update_run_status("r-late", "blocked", "t", None, None, "test", None)
            .unwrap();
        assert_eq!(
            s.list_inflight_paseo_runs()
                .unwrap()
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            vec!["r-early", "r-late"]
        );

        assert_eq!(s.requeue_run("r-early").unwrap(), Requeue::Queued);
        assert_eq!(s.requeue_run("r-early").unwrap(), Requeue::NotWorking);
        assert_eq!(s.run_attempts("r-early").unwrap(), Some(1));
        assert_eq!(s.get_run("r-early").unwrap().unwrap().status, "queued");
        assert_eq!(s.run_attempts("r-unknown").unwrap(), None);
    }

    #[test]
    fn queued_runs_are_not_in_the_unattended_working_runs_sweep() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let mut run = queued_leader_run("r-q", "p1", "2026-08-16T00:00:00Z");
        run.preset_label = Some("claude".into());
        s.insert_run(&run, None).unwrap();
        assert!(s.list_unattended_working_runs().unwrap().is_empty());
        assert!(s.list_working_paseo_runs().unwrap().is_empty());
    }

    #[test]
    fn set_orchestration_enabled_flips_the_flag_on_get_project() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        assert!(!s.get_project("p1").unwrap().unwrap().orchestration_enabled);

        s.set_orchestration_enabled("p1", true).unwrap();
        assert!(s.get_project("p1").unwrap().unwrap().orchestration_enabled);

        s.set_orchestration_enabled("p1", false).unwrap();
        assert!(!s.get_project("p1").unwrap().unwrap().orchestration_enabled);
    }

    /// A database as a pre-D6 build left it: `projects` exists but has no
    /// `orchestration_enabled` column.
    fn legacy_projects_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE projects (
                 id TEXT PRIMARY KEY,
                 name TEXT NOT NULL,
                 root_path TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 last_seen_at TEXT NOT NULL
             );
             INSERT INTO projects VALUES('p1','P1','/proj','2026-07-15T00:00:00Z','2026-07-15T00:00:00Z');",
        )
        .unwrap();
        conn
    }

    #[test]
    fn migration_applies_orchestration_enabled_column_to_a_legacy_database() {
        let store = SqliteStore::from_conn(legacy_projects_conn()).unwrap();
        let c = store.conn.lock().unwrap();

        let version: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert!(has_column(&c, "projects", "orchestration_enabled").unwrap());

        let flag: bool = c
            .query_row(
                "SELECT orchestration_enabled FROM projects WHERE id='p1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!flag, "existing rows must default the new column to off");
    }

    fn mail(s: &SqliteStore, project_id: &str, body: &str) -> i64 {
        s.insert_inbox_message(
            "wd",
            "corr-1",
            project_id,
            "result",
            body,
            "2026-10-22T00:00:00Z",
        )
        .unwrap()
    }

    #[test]
    fn migrate_adds_the_inbox_table_to_a_v6_database_keeping_its_runs() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE runs (
                 id TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 pane_id TEXT NOT NULL,
                 preset_label TEXT,
                 task TEXT NOT NULL,
                 baseline TEXT NOT NULL,
                 marker TEXT NOT NULL,
                 status TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 feature TEXT,
                 final_transcript TEXT,
                 request_id TEXT,
                 caller TEXT,
                 attempts INTEGER NOT NULL DEFAULT 0,
                 notice TEXT,
                 notice_state TEXT,
                 notice_until TEXT
             );
             INSERT INTO runs VALUES('r-a','p1','paseo:a1',NULL,'t','','m','done','t','t',NULL,'fin','req-1','caller',0,NULL,NULL,NULL);
             INSERT INTO runs VALUES('r-b','p1','paseo:a2',NULL,'t','','m','working','t','t',NULL,NULL,'req-2',NULL,1,NULL,NULL,NULL);
             PRAGMA user_version = 6;",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            assert_eq!(
                c.query_row::<i64, _, _>("SELECT COUNT(*) FROM runs", [], |r| r.get(0))
                    .unwrap(),
                2
            );
            super::migrate(&c).unwrap();
            super::migration_7_inbox(&c).unwrap();
        }
        assert_eq!(s.get_run("r-b").unwrap().unwrap().status, "working");
        let seq = mail(&s, "p1", "hello");
        assert_eq!(s.next_inbox_message("wd").unwrap().unwrap().seq, seq);
    }

    #[test]
    fn next_pending_inbox_message_is_the_lowest_seq_and_ack_hides_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s.next_inbox_message("wd").unwrap().is_none());
        let first = mail(&s, "p1", "one");
        let second = mail(&s, "p1", "two");
        s.insert_inbox_message("other", "c", "p1", "result", "x", "t")
            .unwrap();
        assert!(second > first);

        let next = s.next_inbox_message("wd").unwrap().unwrap();
        assert_eq!(next.seq, first);
        assert_eq!(next.recipient, "wd");
        assert_eq!(next.corr, "corr-1");
        assert_eq!(next.project_id, "p1");
        assert_eq!(next.kind, "result");
        assert_eq!(next.body, "one");
        assert_eq!(next.created_at, "2026-10-22T00:00:00Z");
        assert_eq!(next.acked_at, None);
        assert_eq!(next.attempts, 0);
        assert_eq!(next.dead_at, None);

        s.ack_inbox_message(first, "2026-10-22T00:01:00Z").unwrap();
        assert_eq!(s.next_inbox_message("wd").unwrap().unwrap().seq, second);
        s.ack_inbox_message(second, "2026-10-22T00:02:00Z").unwrap();
        assert!(s.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn five_failed_attempts_mark_an_inbox_message_dead_and_next_pending_skips_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        let poison = mail(&s, "p1", "poison");
        let after = mail(&s, "p1", "after");
        for attempt in 1..5 {
            assert!(!s
                .fail_inbox_message(poison, 5, "2026-10-22T00:05:00Z")
                .unwrap());
            let next = s.next_inbox_message("wd").unwrap().unwrap();
            assert_eq!((next.seq, next.attempts), (poison, attempt));
        }
        assert!(s
            .fail_inbox_message(poison, 5, "2026-10-22T00:05:00Z")
            .unwrap());
        assert_eq!(s.next_inbox_message("wd").unwrap().unwrap().seq, after);
    }

    #[test]
    fn prune_deletes_only_acked_inbox_rows_older_than_the_cutoff() {
        let s = SqliteStore::open_in_memory().unwrap();
        let old_acked = mail(&s, "p1", "old");
        let new_acked = mail(&s, "p1", "new");
        let pending = mail(&s, "p1", "pending");
        s.ack_inbox_message(old_acked, "2026-09-01T00:00:00Z")
            .unwrap();
        s.ack_inbox_message(new_acked, "2026-10-21T00:00:00Z")
            .unwrap();

        assert_eq!(s.prune_inbox("2026-09-22T00:00:00Z").unwrap(), 1);
        let c = s.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT seq FROM inbox ORDER BY seq").unwrap();
        let left: Vec<i64> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(left, vec![new_acked, pending]);
    }

    #[test]
    fn delete_project_removes_only_that_projects_inbox_rows() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        mail(&s, "p1", "gone");
        let kept = mail(&s, "p2", "kept");
        s.delete_project("p1").unwrap();
        let next = s.next_inbox_message("wd").unwrap().unwrap();
        assert_eq!((next.seq, next.project_id.as_str()), (kept, "p2"));
        s.ack_inbox_message(kept, "t").unwrap();
        assert!(s.next_inbox_message("wd").unwrap().is_none());
    }

    #[test]
    fn migrate_adds_the_tasks_and_permission_tables_to_a_v7_database_keeping_its_inbox() {
        let conn = Connection::open_in_memory().unwrap();
        super::migration_7_inbox(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO inbox(recipient, corr, project_id, kind, body, created_at)
             VALUES('wd','c-1','p1','result','kept','t');
             PRAGMA user_version = 7;",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        {
            let c = s.conn.lock().unwrap();
            assert_eq!(
                c.query_row::<i64, _, _>("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap(),
                SCHEMA_VERSION
            );
            super::migrate(&c).unwrap();
            super::migration_8_tasks(&c).unwrap();
        }
        assert_eq!(s.next_inbox_message("wd").unwrap().unwrap().body, "kept");
        assert!(s.insert_task("c-1", "p1", "t0").unwrap());
        assert!(s
            .insert_permission_request(&request("q-1", "c-1", "t0"))
            .unwrap());
    }

    fn request(req_id: &str, corr: &str, seen_at: &str) -> PermissionRequest {
        PermissionRequest {
            req_id: req_id.into(),
            corr: corr.into(),
            leader_id: "lead".into(),
            tool: "Bash".into(),
            description: "rm -rf target".into(),
            seen_at: seen_at.into(),
            answered_at: None,
            closed_at: None,
        }
    }

    #[test]
    fn migration_16_adds_a_null_origin_to_every_existing_task_row() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE tasks (
                 corr TEXT PRIMARY KEY,
                 project_id TEXT NOT NULL,
                 leader_id TEXT,
                 state TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 last_delivered_at TEXT,
                 last_mail_at TEXT,
                 nudged_at TEXT,
                 progress_sent_at TEXT,
                 changed_at TEXT NOT NULL,
                 board_sent_at TEXT
             );
             INSERT INTO tasks(corr, project_id, state, created_at, changed_at)
                 VALUES('c-1','p1','open','t1','t1'),('c-2','p1','closed','t2','t2');
             PRAGMA user_version = 15;",
        )
        .unwrap();
        migrate(&conn).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM tasks WHERE origin IS NULL", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rows, 2);
    }

    #[test]
    fn a_task_records_its_origin_once_and_an_unparseable_stored_value_reads_none() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s
            .insert_task_with_origin("c-1", "p1", "t1", Some(TaskOrigin::Telegram))
            .unwrap());
        assert!(!s
            .insert_task_with_origin("c-1", "p1", "t2", Some(TaskOrigin::Cron))
            .unwrap());
        assert_eq!(
            s.get_task("c-1").unwrap().unwrap().origin,
            Some(TaskOrigin::Telegram)
        );
        s.insert_task("c-2", "p1", "t1").unwrap();
        assert_eq!(s.get_task("c-2").unwrap().unwrap().origin, None);
        s.conn
            .lock()
            .unwrap()
            .execute("UPDATE tasks SET origin='bogus' WHERE corr='c-2'", [])
            .unwrap();
        assert_eq!(s.get_task("c-2").unwrap().unwrap().origin, None);
    }

    #[test]
    fn task_origin_parse_refuses_an_unknown_value_naming_the_four() {
        for origin in [
            TaskOrigin::Telegram,
            TaskOrigin::Board,
            TaskOrigin::Cron,
            TaskOrigin::Session,
        ] {
            assert_eq!(TaskOrigin::parse(origin.as_str()), Ok(origin));
        }
        let err = TaskOrigin::parse("bogus").unwrap_err();
        for name in ["telegram", "board", "cron", "session"] {
            assert!(err.contains(name), "{err}");
        }
    }

    #[test]
    fn an_inserted_task_is_open_with_only_its_creation_stamps_and_inserts_once() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s.get_task("c-1").unwrap().is_none());
        assert!(s.insert_task("c-1", "p1", "t1").unwrap());
        assert!(!s.insert_task("c-1", "p2", "t2").unwrap());
        assert_eq!(
            s.get_task("c-1").unwrap().unwrap(),
            WdTask {
                corr: "c-1".into(),
                project_id: "p1".into(),
                leader_id: None,
                state: "open".into(),
                created_at: "t1".into(),
                last_delivered_at: None,
                last_mail_at: None,
                nudged_at: None,
                progress_sent_at: None,
                changed_at: "t1".into(),
                board_sent_at: None,
                origin: None,
            }
        );
    }

    #[test]
    fn delivery_records_the_leader_and_clears_the_nudge_marks() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_task("c-1", "p1", "t1").unwrap();
        s.set_task_nudged("c-1", "t2").unwrap();
        s.set_task_progress_sent("c-1", "t3").unwrap();
        let t = s.get_task("c-1").unwrap().unwrap();
        assert_eq!(
            (t.nudged_at.as_deref(), t.progress_sent_at.as_deref()),
            (Some("t2"), Some("t3"))
        );
        assert_eq!(t.changed_at, "t1");

        s.mark_task_delivered("c-1", "lead", "t4").unwrap();
        let t = s.get_task("c-1").unwrap().unwrap();
        assert_eq!(t.leader_id.as_deref(), Some("lead"));
        assert_eq!(t.last_delivered_at.as_deref(), Some("t4"));
        assert_eq!((t.nudged_at, t.progress_sent_at), (None, None));
        assert_eq!(t.changed_at, "t4");
    }

    #[test]
    fn mail_and_close_stamp_changed_at_and_close_drops_the_task_from_the_open_list() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_task("c-1", "p1", "t1").unwrap();
        s.insert_task("c-2", "p2", "t2").unwrap();
        s.mark_task_mail("c-1", "t3").unwrap();
        let t = s.get_task("c-1").unwrap().unwrap();
        assert_eq!(
            (t.last_mail_at.as_deref(), t.changed_at.as_str()),
            (Some("t3"), "t3")
        );
        let open: Vec<String> = s
            .list_open_tasks()
            .unwrap()
            .into_iter()
            .map(|t| t.corr)
            .collect();
        assert_eq!(open, vec!["c-1", "c-2"]);

        s.close_task("c-1", "t4").unwrap();
        let t = s.get_task("c-1").unwrap().unwrap();
        assert_eq!((t.state.as_str(), t.changed_at.as_str()), ("closed", "t4"));
        let open: Vec<String> = s
            .list_open_tasks()
            .unwrap()
            .into_iter()
            .map(|t| t.corr)
            .collect();
        assert_eq!(open, vec!["c-2"]);
    }

    #[test]
    fn stamping_the_board_marks_every_task() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_task("c-1", "p1", "t1").unwrap();
        s.insert_task("c-2", "p2", "t2").unwrap();
        s.close_task("c-2", "t3").unwrap();
        s.stamp_board_sent("t5").unwrap();
        for corr in ["c-1", "c-2"] {
            let t = s.get_task(corr).unwrap().unwrap();
            assert_eq!(t.board_sent_at.as_deref(), Some("t5"), "{corr}");
        }
        assert_eq!(s.get_task("c-1").unwrap().unwrap().changed_at, "t1");
    }

    #[test]
    fn permission_requests_insert_once_and_answer_or_close_hides_them() {
        let s = SqliteStore::open_in_memory().unwrap();
        assert!(s
            .insert_permission_request(&request("q-1", "c-1", "t1"))
            .unwrap());
        assert!(!s
            .insert_permission_request(&request("q-1", "c-1", "t9"))
            .unwrap());
        s.insert_permission_request(&request("q-2", "c-1", "t2"))
            .unwrap();
        s.insert_permission_request(&request("q-3", "c-1", "t3"))
            .unwrap();
        s.insert_permission_request(&request("q-4", "c-2", "t4"))
            .unwrap();

        let open = s.unanswered_permission_requests("c-1").unwrap();
        assert_eq!(open[0], request("q-3", "c-1", "t3"));
        let ids: Vec<&str> = open.iter().map(|r| r.req_id.as_str()).collect();
        assert_eq!(ids, vec!["q-3", "q-2", "q-1"]);

        s.answer_permission_request("q-3", "t5").unwrap();
        s.close_permission_request("q-1", "t6").unwrap();
        let ids: Vec<String> = s
            .unanswered_permission_requests("c-1")
            .unwrap()
            .into_iter()
            .map(|r| r.req_id)
            .collect();
        assert_eq!(ids, vec!["q-2"]);
        let mut known = s.permission_request_ids("c-1").unwrap();
        known.sort();
        assert_eq!(known, vec!["q-1", "q-2", "q-3"]);
    }

    #[test]
    fn prune_drops_old_closed_tasks_and_old_answered_or_closed_requests_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_task("old-closed", "p1", "2026-08-01").unwrap();
        s.close_task("old-closed", "2026-08-02").unwrap();
        s.insert_task("new-closed", "p1", "2026-08-01").unwrap();
        s.close_task("new-closed", "2026-10-20").unwrap();
        s.insert_task("old-open", "p1", "2026-08-01").unwrap();
        for id in ["old-answered", "old-closed", "new-answered", "old-pending"] {
            s.insert_permission_request(&request(id, "c-1", "2026-08-01"))
                .unwrap();
        }
        s.answer_permission_request("old-answered", "2026-08-02")
            .unwrap();
        s.close_permission_request("old-closed", "2026-08-02")
            .unwrap();
        s.answer_permission_request("new-answered", "2026-10-20")
            .unwrap();

        assert_eq!(s.prune_tasks("2026-09-22").unwrap(), 3);
        assert!(s.get_task("old-closed").unwrap().is_none());
        assert!(s.get_task("new-closed").unwrap().is_some());
        assert!(s.get_task("old-open").unwrap().is_some());
        let mut known = s.permission_request_ids("c-1").unwrap();
        known.sort();
        assert_eq!(known, vec!["new-answered", "old-pending"]);
    }

    #[test]
    fn delete_project_removes_only_that_projects_tasks_and_their_requests() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_task("c-1", "p1", "t1").unwrap();
        s.insert_task("c-2", "p2", "t1").unwrap();
        s.insert_permission_request(&request("q-1", "c-1", "t1"))
            .unwrap();
        s.insert_permission_request(&request("q-2", "c-2", "t1"))
            .unwrap();
        s.delete_project("p1").unwrap();
        assert!(s.get_task("c-1").unwrap().is_none());
        assert!(s.get_task("c-2").unwrap().is_some());
        assert!(s.permission_request_ids("c-1").unwrap().is_empty());
        assert_eq!(s.permission_request_ids("c-2").unwrap(), vec!["q-2"]);
    }

    #[test]
    fn migration_19_adds_null_reply_route_to_existing_runs_and_creates_reply_tables() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        conn.execute_batch(
            "INSERT INTO runs(id, project_id, pane_id, task, baseline, marker, status, created_at, updated_at)
             VALUES('r-old', 'p1', 'pane-1', 't', '', 'm', 'done', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
             PRAGMA user_version = 18;",
        )
        .unwrap();

        let s = SqliteStore::from_conn(conn).unwrap();
        let version: i64 = s
            .conn
            .lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(s.run_reply_route("r-old").unwrap(), None);
        assert_eq!(s.reply_delivery_counts().unwrap(), (0, 0, 0, 0));
    }

    #[test]
    fn set_run_reply_route_writes_once_and_refuses_to_overwrite() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run(&sample_run(), None).unwrap();

        let route_a = RouteId::parse("dot-a").unwrap();
        let route_b = RouteId::parse("dot-b").unwrap();

        assert!(s.set_run_reply_route("r1", &route_a).unwrap());
        assert!(!s.set_run_reply_route("r1", &route_b).unwrap());
        assert_eq!(s.run_reply_route("r1").unwrap().as_deref(), Some("dot-a"));
    }

    #[test]
    fn accept_reply_event_replays_return_false_and_leave_one_delivery_row() {
        let s = SqliteStore::open_in_memory().unwrap();
        let ev = ReplyEvent {
            event_id: "r1:completed".into(),
            route_id: "dot-a".into(),
            project_id: "p1".into(),
            run_id: "r1".into(),
            kind: ReplyKind::Completed,
            status: "done".into(),
            text: "finished".into(),
            created_at: "2026-11-28T12:00:00Z".into(),
        };
        assert!(s.accept_reply_event(&ev, "2026-11-28T12:00:00Z").unwrap());
        assert!(!s.accept_reply_event(&ev, "2026-11-28T12:00:05Z").unwrap());

        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 0, 0, 0));
        let for_run = s.reply_events_for_run("r1").unwrap();
        assert_eq!(for_run.len(), 1);
        assert_eq!(for_run[0].event, ev);
        assert_eq!(for_run[0].state, DeliveryState::Pending);
        assert_eq!(for_run[0].attempts, 0);
    }

    #[test]
    fn reply_delivery_lifecycle_and_delete_project() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let ev1 = ReplyEvent {
            event_id: "r1:needs_input:1".into(),
            route_id: "dot-a".into(),
            project_id: "p1".into(),
            run_id: "r1".into(),
            kind: ReplyKind::NeedsInput,
            status: "working".into(),
            text: "q1".into(),
            created_at: "2026-11-28T12:00:00Z".into(),
        };
        let ev2 = ReplyEvent {
            event_id: "r2:completed".into(),
            route_id: "dot-a".into(),
            project_id: "p2".into(),
            run_id: "r2".into(),
            kind: ReplyKind::Completed,
            status: "done".into(),
            text: "ok".into(),
            created_at: "2026-11-28T12:00:01Z".into(),
        };
        s.accept_reply_event(&ev1, "2026-11-28T12:00:00Z").unwrap();
        s.accept_reply_event(&ev2, "2026-11-28T12:00:10Z").unwrap();

        let due = s.due_reply_deliveries("2026-11-28T12:00:05Z", 10).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].event.event_id, "r1:needs_input:1");

        assert!(s
            .fail_reply_delivery("r1:needs_input:1", 1, "2026-11-28T12:00:30Z", "err1")
            .unwrap());
        assert!(s
            .mark_reply_delivered("r1:needs_input:1", "2026-11-28T12:00:31Z")
            .unwrap());
        assert!(!s.mark_reply_dead("r1:needs_input:1", "late").unwrap());
        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 1, 0, 0));

        s.delete_project("p1").unwrap();
        assert!(s.reply_events_for_run("r1").unwrap().is_empty());
        assert_eq!(s.reply_events_for_run("r2").unwrap().len(), 1);
        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 0, 0, 0));
    }

    fn reply_event(event_id: &str, project_id: &str, run_id: &str) -> ReplyEvent {
        ReplyEvent {
            event_id: event_id.into(),
            route_id: "dot-a".into(),
            project_id: project_id.into(),
            run_id: run_id.into(),
            kind: ReplyKind::Completed,
            status: "done".into(),
            text: format!("text of {event_id}"),
            created_at: "2026-11-28T12:00:00Z".into(),
        }
    }

    fn store_with_one_event_in_each_state() -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        for id in ["e-pending", "e-delivered", "e-dead", "e-route-error"] {
            assert!(s
                .accept_reply_event(&reply_event(id, "p1", id), "2026-11-28T12:00:00Z")
                .unwrap());
        }
        assert!(s
            .mark_reply_delivered("e-delivered", "2026-11-28T12:00:01Z")
            .unwrap());
        assert!(s.mark_reply_dead("e-dead", "gave up").unwrap());
        assert!(s
            .mark_reply_route_error("e-route-error", "route gone")
            .unwrap());
        s
    }

    #[test]
    fn due_reply_deliveries_never_returns_a_delivered_dead_or_route_error_row() {
        let s = store_with_one_event_in_each_state();
        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 1, 1, 1));
        let due = s.due_reply_deliveries("9999-12-31T23:59:59Z", 100).unwrap();
        let ids: Vec<&str> = due.iter().map(|d| d.event.event_id.as_str()).collect();
        assert_eq!(ids, vec!["e-pending"]);
        assert!(due.iter().all(|d| d.state == DeliveryState::Pending));

        assert!(s
            .mark_reply_delivered("e-pending", "2026-11-28T12:00:02Z")
            .unwrap());
        assert!(s
            .due_reply_deliveries("9999-12-31T23:59:59Z", 100)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn mark_calls_on_a_non_pending_row_change_nothing() {
        let s = store_with_one_event_in_each_state();
        for id in ["e-delivered", "e-dead", "e-route-error"] {
            let before = s.reply_events_for_run(id).unwrap();
            assert_eq!(before.len(), 1);
            assert!(!s.mark_reply_delivered(id, "2026-11-28T13:00:00Z").unwrap());
            assert!(!s
                .fail_reply_delivery(id, 9, "2026-11-28T13:00:30Z", "late failure")
                .unwrap());
            assert!(!s.mark_reply_dead(id, "late dead").unwrap());
            assert!(!s.mark_reply_route_error(id, "late route error").unwrap());
            assert_eq!(s.reply_events_for_run(id).unwrap(), before);
        }
        assert!(!s
            .mark_reply_delivered("no-such-event", "2026-11-28T13:00:00Z")
            .unwrap());
        assert!(!s.mark_reply_dead("no-such-event", "x").unwrap());
        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 1, 1, 1));
    }

    #[test]
    fn delete_project_removes_reply_rows_of_that_project_only() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        let mut p2 = sample_project();
        p2.id = "p2".into();
        p2.root_path = PathBuf::from("/proj2");
        s.upsert_project(&p2).unwrap();

        let now = "2026-11-28T12:00:00Z";
        for (event_id, project, run) in [
            ("a1:completed", "p1", "a1"),
            ("a2:completed", "p1", "a2"),
            ("b1:completed", "p2", "b1"),
            ("b2:completed", "p2", "b2"),
        ] {
            assert!(s
                .accept_reply_event(&reply_event(event_id, project, run), now)
                .unwrap());
        }
        assert!(s
            .mark_reply_delivered("a2:completed", "2026-11-28T12:00:01Z")
            .unwrap());
        assert!(s.mark_reply_dead("b2:completed", "gave up").unwrap());
        let b1_before = s.reply_events_for_run("b1").unwrap();
        let b2_before = s.reply_events_for_run("b2").unwrap();

        s.delete_project("p1").unwrap();

        assert!(s.reply_events_for_run("a1").unwrap().is_empty());
        assert!(s.reply_events_for_run("a2").unwrap().is_empty());
        assert_eq!(s.reply_events_for_run("b1").unwrap(), b1_before);
        assert_eq!(s.reply_events_for_run("b2").unwrap(), b2_before);
        assert_eq!(s.reply_delivery_counts().unwrap(), (1, 0, 1, 0));
        let orphans: i64 = s
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM reply_deliveries d
                 WHERE NOT EXISTS (SELECT 1 FROM reply_events e WHERE e.event_id = d.event_id)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphans, 0);
        assert!(s
            .accept_reply_event(&reply_event("a1:completed", "p1", "a1"), now)
            .unwrap());
    }

    fn corr_run(s: &SqliteStore, id: &str, request_id: &str, status: &str, at: &str) {
        let mut run = queued_leader_run(id, "p1", at);
        run.status = status.into();
        s.insert_run_with_request(&run, None, Some(request_id), Some("caller"))
            .unwrap();
    }

    fn ask(s: &SqliteStore, corr: &str, at: &str) -> i64 {
        s.insert_inbox_message("wd", corr, "p1", "question", "which one?", at)
            .unwrap()
    }

    #[test]
    fn migration_20_backfills_only_the_closed_task_and_later_run_questions() {
        let store = SqliteStore::open_in_memory().unwrap();
        let conn = store.conn.lock().unwrap();
        conn.execute_batch(
            "ALTER TABLE inbox DROP COLUMN answered_at;
             PRAGMA user_version = 19;
             INSERT INTO tasks(corr, project_id, state, created_at, changed_at)
                 VALUES('c-closed','p1','closed','t','t'),('c-open','p1','open','t','t');
             INSERT INTO runs(id,project_id,pane_id,task,baseline,marker,status,created_at,updated_at,request_id)
                 VALUES('r-old','p1','paseo:a','t','','m','done','2026-01-01T00:00:00Z','t','c-later'),
                       ('r-new','p1','paseo:a','t','','m','done','2026-01-03T00:00:00Z','t','c-later:2'),
                       ('r-same','p1','paseo:a','t','','m','done','2026-01-01T00:00:00Z','t','c-before');
             INSERT INTO inbox(recipient,corr,project_id,kind,body,created_at) VALUES
                 ('wd','c-closed','p1','question','q1','2026-01-02T00:00:00Z'),
                 ('wd','c-open','p1','question','q2','2026-01-02T00:00:00Z'),
                 ('wd','c-later','p1','question','q3','2026-01-02T00:00:00Z'),
                 ('wd','c-before','p1','question','q4','2026-01-02T00:00:00Z'),
                 ('wd','c-later','p1','result','r5','2026-01-02T00:00:00Z');",
        )
        .unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let mut stmt = conn
            .prepare("SELECT body, answered_at FROM inbox ORDER BY seq")
            .unwrap();
        let rows: Vec<(String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let stamp = Some("2026-01-02T00:00:00Z".to_string());
        assert_eq!(
            rows,
            vec![
                ("q1".to_string(), stamp.clone()),
                ("q2".to_string(), None),
                ("q3".to_string(), stamp),
                ("q4".to_string(), None),
                ("r5".to_string(), None),
            ]
        );
    }

    #[test]
    fn a_v19_database_opens_as_v20_keeping_every_inbox_row() {
        let conn = Connection::open_in_memory().unwrap();
        super::migration_7_inbox(&conn).unwrap();
        super::migration_8_tasks(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO inbox(recipient, corr, project_id, kind, body, created_at)
             VALUES('wd','c-1','p1','question','kept','t');
             PRAGMA user_version = 19;",
        )
        .unwrap();
        let s = SqliteStore::from_conn(conn).unwrap();
        let q = s.unanswered_questions().unwrap();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].body, "kept");
    }

    #[test]
    fn answer_questions_stamps_a_corr_once_and_a_second_call_returns_zero() {
        let s = SqliteStore::open_in_memory().unwrap();
        ask(&s, "c-1", "2026-01-01T00:00:00Z");
        ask(&s, "c-1", "2026-01-01T00:00:01Z");
        ask(&s, "c-2", "2026-01-01T00:00:02Z");
        assert_eq!(s.answer_questions("c-1", "t").unwrap(), 2);
        assert_eq!(s.answer_questions("c-1", "t2").unwrap(), 0);
        let left = s.unanswered_questions().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].corr, "c-2");
    }

    #[test]
    fn unanswered_questions_skip_closed_task_corrs_and_list_oldest_first() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.insert_task("c-closed", "p1", "t0").unwrap();
        s.close_task("c-closed", "t1").unwrap();
        s.insert_task("c-open", "p1", "t0").unwrap();
        ask(&s, "c-closed", "2026-01-01T00:00:00Z");
        let late = ask(&s, "c-open", "2026-01-03T00:00:00Z");
        let early = ask(&s, "c-none", "2026-01-02T00:00:00Z");
        s.insert_inbox_message("wd", "c-open", "p1", "result", "r", "2026-01-01T00:00:00Z")
            .unwrap();
        let seqs: Vec<i64> = s
            .unanswered_questions()
            .unwrap()
            .iter()
            .map(|q| q.seq)
            .collect();
        assert_eq!(seqs, vec![early, late]);
    }

    fn corr_run_on(s: &SqliteStore, id: &str, request_id: &str, pane: &str, at: &str) {
        let mut run = queued_leader_run(id, "p1", at);
        run.pane_id = pane.into();
        run.status = "done".into();
        s.insert_run_with_request(&run, None, Some(request_id), Some("caller"))
            .unwrap();
    }

    #[test]
    fn open_question_on_pane_finds_the_question_whose_newest_run_sits_on_that_pane() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        corr_run_on(&s, "r-1", "c-1", "paseo:old", "2026-01-01T00:00:00Z");
        corr_run_on(&s, "r-2", "c-1:2", "paseo:new", "2026-01-02T00:00:00Z");
        corr_run_on(&s, "r-3", "c-closed", "paseo:shut", "2026-01-01T00:00:00Z");
        s.insert_task("c-closed", "p1", "t0").unwrap();
        s.close_task("c-closed", "t1").unwrap();
        let seq = ask(&s, "c-1", "2026-01-03T00:00:00Z");
        ask(&s, "c-closed", "2026-01-03T00:00:00Z");
        let found = s.open_question_on_pane("paseo:new").unwrap().unwrap();
        assert_eq!((found.seq, found.corr.as_str()), (seq, "c-1"));
        assert!(s.open_question_on_pane("paseo:old").unwrap().is_none());
        assert!(s.open_question_on_pane("paseo:shut").unwrap().is_none());
        s.answer_questions("c-1", "t").unwrap();
        assert!(s.open_question_on_pane("paseo:new").unwrap().is_none());
    }

    #[test]
    fn list_open_runs_leaves_out_done_and_lost_rows_and_runs_for_corr_matches_the_family() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        corr_run(&s, "r-1", "c-1", "done", "2026-01-01T00:00:00Z");
        corr_run(&s, "r-2", "c-1:2", "working", "2026-01-02T00:00:00Z");
        corr_run(&s, "r-3", "c-10", "queued", "2026-01-03T00:00:00Z");
        corr_run(&s, "r-4", "c-3", "lost", "2026-01-04T00:00:00Z");
        corr_run(&s, "r-5", "c-5", "blocked", "2026-01-05T00:00:00Z");
        let open: Vec<String> = s
            .list_open_runs()
            .unwrap()
            .into_iter()
            .map(|r| r.run.id)
            .collect();
        assert_eq!(open, vec!["r-5", "r-3", "r-2"]);
        let fam = s.runs_for_corr("c-1").unwrap();
        let ids: Vec<&str> = fam.iter().map(|r| r.run.id.as_str()).collect();
        assert_eq!(ids, vec!["r-2", "r-1"]);
        assert_eq!(fam[0].request_id.as_deref(), Some("c-1:2"));
        assert_eq!(fam[0].caller.as_deref(), Some("caller"));
    }

    #[test]
    fn runs_for_corr_takes_a_run_id_and_the_reply_runs_queued_under_it() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        corr_run(&s, "r-1", "c-1", "blocked", "2026-01-01T00:00:00Z");
        corr_run(&s, "r-2", "r-1:1", "queued", "2026-01-02T00:00:00Z");
        corr_run(&s, "r-3", "c-9", "working", "2026-01-03T00:00:00Z");
        let fam = s.runs_for_corr("r-1").unwrap();
        let ids: Vec<&str> = fam.iter().map(|r| r.run.id.as_str()).collect();
        assert_eq!(ids, vec!["r-2", "r-1"]);
    }

    #[test]
    fn list_open_runs_breaks_a_created_at_tie_by_newest_insert() {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        corr_run(&s, "r-a", "c-a", "queued", "2026-01-01T00:00:00Z");
        corr_run(&s, "r-b", "c-b", "working", "2026-01-01T00:00:00Z");
        corr_run(&s, "r-c", "c-c", "blocked", "2026-01-01T00:00:00Z");
        let open: Vec<String> = s
            .list_open_runs()
            .unwrap()
            .into_iter()
            .map(|r| r.run.id)
            .collect();
        assert_eq!(open, vec!["r-c", "r-b", "r-a"]);
    }

    #[test]
    fn migration_20_leaves_a_question_whose_only_later_run_is_a_prefix_sibling() {
        let store = SqliteStore::open_in_memory().unwrap();
        let conn = store.conn.lock().unwrap();
        conn.execute_batch(
            "ALTER TABLE inbox DROP COLUMN answered_at;
             PRAGMA user_version = 19;
             INSERT INTO runs(id,project_id,pane_id,task,baseline,marker,status,created_at,updated_at,request_id)
                 VALUES('r-sib','p1','paseo:a','t','','m','done','2026-01-03T00:00:00Z','t','c-1x'),
                       ('r-sib2','p1','paseo:a','t','','m','done','2026-01-03T00:00:00Z','t','c-10:2'),
                       ('r-fam','p1','paseo:a','t','','m','done','2026-01-03T00:00:00Z','t','c-2:3');
             INSERT INTO inbox(recipient,corr,project_id,kind,body,created_at) VALUES
                 ('wd','c-1','p1','question','sibling','2026-01-02T00:00:00Z'),
                 ('wd','c-2','p1','question','family','2026-01-02T00:00:00Z'),
                 ('wd','c-9','p1','question','alone','2026-01-02T00:00:00Z');",
        )
        .unwrap();
        migrate(&conn).unwrap();
        let mut stmt = conn
            .prepare("SELECT body, answered_at FROM inbox ORDER BY seq")
            .unwrap();
        let rows: Vec<(String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(
            rows,
            vec![
                ("sibling".to_string(), None),
                (
                    "family".to_string(),
                    Some("2026-01-02T00:00:00Z".to_string())
                ),
                ("alone".to_string(), None),
            ]
        );
    }

    #[test]
    fn open_permission_requests_hold_only_unanswered_and_unclosed_rows() {
        let s = SqliteStore::open_in_memory().unwrap();
        for (id, corr, at) in [("a", "c-1", "t1"), ("b", "c-2", "t2"), ("c", "c-3", "t3")] {
            s.insert_permission_request(&request(id, corr, at)).unwrap();
        }
        s.answer_permission_request("a", "t9").unwrap();
        s.close_permission_request("b", "t9").unwrap();
        let open = s.open_permission_requests().unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].req_id, "c");
    }

    fn store_with_run(status: &str) -> SqliteStore {
        let s = SqliteStore::open_in_memory().unwrap();
        s.upsert_project(&sample_project()).unwrap();
        s.insert_run(&sample_run(), None).unwrap();
        s.update_run_status(
            "r1",
            status,
            "2026-08-16T00:01:00Z",
            None,
            None,
            "test",
            None,
        )
        .unwrap();
        s
    }

    #[test]
    fn a_terminal_status_is_never_overwritten_and_the_refusal_is_recorded() {
        for terminal in ["done", "lost", "dismissed", "timeout"] {
            let s = store_with_run(terminal);
            let refused = s
                .update_run_status(
                    "r1",
                    "working",
                    "2026-08-16T00:02:00Z",
                    None,
                    None,
                    "reaper",
                    Some("late"),
                )
                .unwrap();
            assert_eq!(
                refused,
                StatusWrite::Refused {
                    current: terminal.into()
                }
            );
            let refused = s
                .finish_run(
                    "r1",
                    "lost",
                    "2026-08-16T00:03:00Z",
                    Some("t"),
                    None,
                    "delivery",
                    None,
                )
                .unwrap();
            if terminal == "lost" {
                assert_eq!(refused, StatusWrite::Applied);
            } else {
                assert_eq!(
                    refused,
                    StatusWrite::Refused {
                        current: terminal.into()
                    }
                );
            }
            assert_eq!(s.get_run("r1").unwrap().unwrap().status, terminal);
            let rows = s.run_transitions("r1").unwrap();
            assert_eq!(rows.len(), 3);
            assert!(rows[0].applied);
            assert!(!rows[1].applied);
            assert_eq!(rows[1].from_status.as_deref(), Some(terminal));
            assert_eq!(rows[1].to_status, "working");
            assert_eq!(rows[1].actor, "reaper");
            assert_eq!(rows[1].reason.as_deref(), Some("late"));
        }
    }

    #[test]
    fn a_same_status_rewrite_of_a_terminal_run_is_allowed() {
        let s = store_with_run("done");
        let written = s
            .finish_run(
                "r1",
                "done",
                "2026-08-16T00:02:00Z",
                Some("late reply"),
                None,
                "delivery",
                Some("late reply"),
            )
            .unwrap();
        assert_eq!(written, StatusWrite::Applied);
        assert_eq!(
            s.run_final_transcript("r1").unwrap().as_deref(),
            Some("late reply")
        );
        let rows = s.run_transitions("r1").unwrap();
        assert!(rows.last().unwrap().applied);
    }

    #[test]
    fn blocked_may_become_done_and_working_may_become_lost() {
        let s = store_with_run("blocked");
        assert_eq!(
            s.update_run_status(
                "r1",
                "done",
                "2026-08-16T00:02:00Z",
                None,
                None,
                "await",
                None
            )
            .unwrap(),
            StatusWrite::Applied
        );
        assert_eq!(s.get_run("r1").unwrap().unwrap().status, "done");
        let s = store_with_run("working");
        assert_eq!(
            s.finish_run(
                "r1",
                "lost",
                "2026-08-16T00:02:00Z",
                None,
                None,
                "reaper",
                None
            )
            .unwrap(),
            StatusWrite::Applied
        );
        assert_eq!(s.get_run("r1").unwrap().unwrap().status, "lost");
    }

    #[test]
    fn a_write_to_a_missing_run_reports_missing_and_records_nothing() {
        let s = store_with_run("working");
        assert_eq!(
            s.update_run_status("nope", "done", "t", None, None, "test", None)
                .unwrap(),
            StatusWrite::Missing
        );
        assert!(s.run_transitions("nope").unwrap().is_empty());
    }

    #[test]
    fn a_successful_write_and_a_touch_set_last_signal_at() {
        let s = store_with_run("working");
        let signal = |s: &SqliteStore| -> Option<String> {
            s.conn
                .lock()
                .unwrap()
                .query_row("SELECT last_signal_at FROM runs WHERE id='r1'", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        assert_eq!(signal(&s).as_deref(), Some("2026-08-16T00:01:00Z"));
        s.touch_run_signal("r1", "2026-08-16T00:09:00Z").unwrap();
        assert_eq!(signal(&s).as_deref(), Some("2026-08-16T00:09:00Z"));
    }

    #[test]
    fn requeue_stops_at_the_attempt_cap() {
        let s = store_with_run("working");
        for _ in 0..MAX_RUN_ATTEMPTS {
            assert_eq!(s.requeue_run("r1").unwrap(), Requeue::Queued);
            s.update_run_status("r1", "working", "t", None, None, "test", None)
                .unwrap();
        }
        assert_eq!(s.requeue_run("r1").unwrap(), Requeue::Capped);
        assert_eq!(s.run_attempts("r1").unwrap(), Some(MAX_RUN_ATTEMPTS));
        assert_eq!(s.get_run("r1").unwrap().unwrap().status, "working");
    }

    #[test]
    fn dismiss_on_a_done_run_is_refused_and_recorded() {
        let s = store_with_run("done");
        let written = s
            .update_run_status(
                "r1",
                "dismissed",
                "2026-08-16T00:02:00Z",
                None,
                None,
                "dismiss",
                None,
            )
            .unwrap();
        assert_eq!(
            written,
            StatusWrite::Refused {
                current: "done".into()
            }
        );
        assert_eq!(s.get_run("r1").unwrap().unwrap().status, "done");
        let last = s.run_transitions("r1").unwrap().pop().unwrap();
        assert_eq!(last.from_status.as_deref(), Some("done"));
        assert_eq!(last.to_status, "dismissed");
        assert_eq!(last.actor, "dismiss");
        assert!(!last.applied);
    }

    #[test]
    fn every_applied_write_records_its_actor_from_to_and_time() {
        let s = store_with_run("working");
        s.update_run_status(
            "r1",
            "blocked",
            "2026-08-16T00:02:00Z",
            None,
            None,
            "notify",
            None,
        )
        .unwrap();
        s.finish_run(
            "r1",
            "done",
            "2026-08-16T00:03:00Z",
            Some("reply"),
            None,
            "await",
            Some("marker seen"),
        )
        .unwrap();
        let rows: Vec<_> = s
            .run_transitions("r1")
            .unwrap()
            .into_iter()
            .map(|t| {
                (
                    t.from_status,
                    t.to_status,
                    t.actor,
                    t.at,
                    t.applied,
                    t.reason,
                )
            })
            .collect();
        assert_eq!(
            rows[1..],
            [
                (
                    Some("working".to_string()),
                    "blocked".to_string(),
                    "notify".to_string(),
                    "2026-08-16T00:02:00Z".to_string(),
                    true,
                    None,
                ),
                (
                    Some("blocked".to_string()),
                    "done".to_string(),
                    "await".to_string(),
                    "2026-08-16T00:03:00Z".to_string(),
                    true,
                    Some("marker seen".to_string()),
                ),
            ]
        );
    }
}

use crate::bee::{parse_rfc3339, read_live_sessions, BeeSession};
use crate::worktree_ledger::{feature_of, RawWorktree};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

const MAIN_WORKSPACE: &str = "main";
const HOLDS_FILE: &str = ".bee/runtime/cross-worktree-holds.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hold {
    pub holder: Option<String>,
    pub feature: Option<String>,
    pub cell: Option<String>,
    pub worker: Option<String>,
    pub session: Option<String>,
    pub until: Option<String>,
    #[serde(skip)]
    pub unclear: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Touch {
    pub holder: Option<String>,
    pub feature: Option<String>,
    pub session: String,
    pub at: OffsetDateTime,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoldBook {
    pub live: Vec<Hold>,
    pub touches: Vec<Touch>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LeaderState {
    pub run_id: String,
    pub run_status: String,
    pub leader: Option<String>,
    pub leader_status: Option<String>,
    pub waiting_for: Option<String>,
    pub waiting_until: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenRun {
    pub id: String,
    pub status: String,
    pub feature: Option<String>,
    pub started_at: Option<OffsetDateTime>,
    pub leader: Option<String>,
    pub leader_status: Option<String>,
    pub session: Option<String>,
    pub waiting_for: Option<String>,
    pub waiting_until: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ownership {
    pub live: Vec<String>,
    pub unclear: Vec<String>,
    pub holds: Vec<Hold>,
    pub leaders: Vec<LeaderState>,
}

struct Workspace {
    id: String,
    root: PathBuf,
    created_at: Option<OffsetDateTime>,
}

pub struct Evidence {
    now: OffsetDateTime,
    holds: HoldBook,
    workspaces: Vec<Workspace>,
    sessions: Vec<BeeSession>,
    session_errors: Vec<String>,
    runs: Result<Vec<OpenRun>, String>,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn push_once(list: &mut Vec<String>, line: String) {
    if !list.contains(&line) {
        list.push(line);
    }
}

fn worker_of(root: &Path, cell: &str) -> Option<String> {
    if cell.contains(['/', '\\']) || cell.starts_with('.') {
        return None;
    }
    let raw = std::fs::read_to_string(root.join(".bee/cells").join(format!("{cell}.json"))).ok()?;
    let doc: Value = serde_json::from_str(&raw).ok()?;
    text(doc.get("trace")?, "worker").filter(|w| !w.contains(['/', '\\']))
}

fn expiry(entry: &Value) -> Result<OffsetDateTime, String> {
    let ttl = entry
        .get("ttl_seconds")
        .and_then(Value::as_f64)
        .filter(|t| t.is_finite() && *t > 0.0)
        .ok_or("has no usable ttl_seconds")?;
    let from = text(entry, "mirrored_at")
        .as_deref()
        .and_then(parse_rfc3339)
        .ok_or("has no readable mirrored_at")?;
    Duration::checked_seconds_f64(ttl)
        .and_then(|d| from.checked_add(d))
        .ok_or_else(|| "has an expiry out of range".to_string())
}

pub fn parse_holds(raw: &str, now: OffsetDateTime) -> HoldBook {
    let failed = |why: &str| HoldBook {
        error: Some(format!("{HOLDS_FILE} {why}")),
        ..HoldBook::default()
    };
    let Ok(doc) = serde_json::from_str::<Value>(raw) else {
        return failed("is not valid JSON");
    };
    let Some(entries) = doc.get("holds").and_then(Value::as_array) else {
        return failed("has no holds list");
    };
    let mut book = HoldBook::default();
    let mut latest: Vec<Option<OffsetDateTime>> = Vec::new();
    for entry in entries {
        if !entry.is_object() {
            book.error = Some(format!("{HOLDS_FILE} has an entry that is not an object"));
            continue;
        }
        let holder = text(entry, "holder");
        let feature = text(entry, "feature");
        let session = text(entry, "session");
        let from = text(entry, "mirrored_at")
            .as_deref()
            .and_then(parse_rfc3339);
        if let (Some(session), Some(at)) = (&session, from) {
            book.touches.push(Touch {
                holder: holder.clone(),
                feature: feature.clone(),
                session: session.clone(),
                at,
            });
        }
        if entry.get("released_at").is_some_and(|r| !r.is_null()) {
            continue;
        }
        let until = expiry(entry);
        if until.as_ref().is_ok_and(|at| *at <= now) {
            continue;
        }
        if holder.is_none() && feature.is_none() {
            book.error = Some(format!(
                "{HOLDS_FILE} has a live hold that names neither holder nor feature"
            ));
            continue;
        }
        let hold = Hold {
            holder,
            feature,
            cell: text(entry, "cell"),
            worker: None,
            session,
            until: until.as_ref().ok().and_then(|at| at.format(&Rfc3339).ok()),
            unclear: until.as_ref().err().cloned(),
        };
        let same = book.live.iter().position(|h| {
            h.holder == hold.holder
                && h.feature == hold.feature
                && h.cell == hold.cell
                && h.session == hold.session
                && h.unclear.is_some() == hold.unclear.is_some()
        });
        match same {
            Some(i) if until.as_ref().ok() > latest[i].as_ref() => {
                latest[i] = until.ok();
                book.live[i].until = hold.until;
            }
            Some(_) => {}
            None => {
                latest.push(until.ok());
                book.live.push(hold);
            }
        }
    }
    book
}

pub fn read_holds(root: &Path, now: OffsetDateTime) -> HoldBook {
    let raw = match std::fs::read_to_string(root.join(HOLDS_FILE)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return HoldBook::default(),
        Err(e) => {
            return HoldBook {
                error: Some(format!("{HOLDS_FILE} could not be read ({e})")),
                ..HoldBook::default()
            }
        }
    };
    let mut book = parse_holds(&raw, now);
    for hold in &mut book.live {
        hold.worker = hold.cell.as_deref().and_then(|cell| worker_of(root, cell));
    }
    book
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn read_workspaces(root: &Path) -> Vec<Workspace> {
    let Ok(entries) = std::fs::read_dir(root.join(".bee/runtime/workspaces")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let doc: Value = serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()?;
            Some(Workspace {
                id: text(&doc, "id")?,
                root: canonical(Path::new(&text(&doc, "root")?)),
                created_at: text(&doc, "created_at").as_deref().and_then(parse_rfc3339),
            })
        })
        .collect()
}

fn named(raw: &RawWorktree, name: &str) -> bool {
    feature_of(raw.branch.as_deref()).as_deref() == Some(name)
        || raw.path.file_name().is_some_and(|n| n == name)
}

impl Hold {
    pub fn work(&self) -> String {
        let cell = match (&self.cell, &self.feature) {
            (Some(cell), _) => format!("cell {cell}"),
            (None, Some(feature)) => format!("feature {feature}"),
            (None, None) => "a bee hold".to_string(),
        };
        match &self.worker {
            Some(worker) => format!("worker {worker} on {cell}"),
            None => cell,
        }
    }

    fn line(&self) -> String {
        let feature = match (&self.cell, &self.feature) {
            (Some(_), Some(feature)) => format!(" of feature {feature}"),
            _ => String::new(),
        };
        format!(
            "A bee hold for {}{feature} runs until {}.",
            self.work(),
            self.until.as_deref().unwrap_or("an unknown time")
        )
    }
}

impl Evidence {
    pub fn read(root: &Path, now: OffsetDateTime, runs: Result<Vec<OpenRun>, String>) -> Self {
        let (sessions, session_errors) = read_live_sessions(root, now);
        Evidence {
            now,
            holds: read_holds(root, now),
            workspaces: read_workspaces(root),
            sessions,
            session_errors,
            runs,
        }
    }

    fn by_workspace(&self, raws: &[RawWorktree], id: &str) -> Vec<usize> {
        if id == MAIN_WORKSPACE {
            return Vec::new();
        }
        let record = self.workspaces.iter().find(|w| w.id == id);
        let recorded = record.and_then(|w| raws.iter().position(|r| canonical(&r.path) == w.root));
        match recorded {
            Some(at) => vec![at],
            None => (0..raws.len()).filter(|i| named(&raws[*i], id)).collect(),
        }
    }

    fn place(
        &self,
        raws: &[RawWorktree],
        holder: Option<&str>,
        feature: Option<&str>,
    ) -> Vec<usize> {
        let mut found = holder.map_or_else(Vec::new, |id| self.by_workspace(raws, id));
        if let Some(feature) = feature {
            found.extend((0..raws.len()).filter(|i| named(&raws[*i], feature)));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn changed_since(&self, raw: &RawWorktree, start: OffsetDateTime) -> bool {
        let committed = raw.last_commit_at.as_deref().and_then(parse_rfc3339);
        let path = canonical(&raw.path);
        let created = self
            .workspaces
            .iter()
            .find(|w| w.root == path)
            .and_then(|w| w.created_at);
        [committed, created]
            .into_iter()
            .flatten()
            .any(|t| t >= start)
    }

    fn leader_state(&self, run: &OpenRun) -> LeaderState {
        let held = self
            .holds
            .live
            .iter()
            .filter(|h| h.session.is_some() && h.session == run.session);
        let mut works: Vec<String> = Vec::new();
        let mut until: Option<String> = None;
        for hold in held {
            push_once(&mut works, hold.work());
            until = until.max(hold.until.clone());
        }
        let (waiting_for, waiting_until) = match &run.waiting_for {
            Some(why) => (Some(why.clone()), run.waiting_until.clone()),
            None if works.is_empty() => (None, None),
            None => (Some(works.join(", ")), until),
        };
        LeaderState {
            run_id: run.id.clone(),
            run_status: run.status.clone(),
            leader: run.leader.clone(),
            leader_status: run.leader_status.clone(),
            waiting_for,
            waiting_until,
        }
    }

    fn apply_holds(&self, raws: &[RawWorktree], out: &mut [Ownership]) {
        for hold in &self.holds.live {
            let at = self.place(raws, hold.holder.as_deref(), hold.feature.as_deref());
            for i in &at {
                out[*i].holds.push(hold.clone());
                match &hold.unclear {
                    _ if at.len() > 1 => out[*i].unclear.push(format!(
                        "The bee hold for {} matches {} worktrees.",
                        hold.work(),
                        at.len()
                    )),
                    Some(why) => out[*i]
                        .unclear
                        .push(format!("The bee hold for {} {why}.", hold.work())),
                    None => push_once(&mut out[*i].live, hold.line()),
                }
            }
        }
        if let Some(error) = &self.holds.error {
            for own in out.iter_mut() {
                own.unclear.push(format!("{error}."));
            }
        }
    }

    fn apply_sessions(&self, raws: &[RawWorktree], out: &mut [Ownership]) {
        for (raw, own) in raws.iter().zip(out.iter_mut()) {
            let (live, errors) = read_live_sessions(&raw.path, self.now);
            if !live.is_empty() {
                own.live.push("A live bee session runs here.".into());
            }
            for error in errors.iter().chain(&self.session_errors) {
                push_once(
                    &mut own.unclear,
                    format!("A recent bee session record is unreadable: {error}."),
                );
            }
        }
        for session in &self.sessions {
            let workspace = session.workspace_id.as_deref();
            let at = self.place(raws, workspace, session.lane.as_deref());
            for i in &at {
                match at.len() {
                    1 => push_once(
                        &mut out[*i].live,
                        "A live bee session is bound to this worktree.".into(),
                    ),
                    n => push_once(
                        &mut out[*i].unclear,
                        format!("One live bee session matches {n} worktrees."),
                    ),
                }
            }
        }
    }

    fn apply_run(&self, raws: &[RawWorktree], run: &OpenRun, out: &mut [Ownership]) {
        let mut add = |i: usize, live: bool, line: String| {
            let own = &mut out[i];
            push_once(
                if live {
                    &mut own.live
                } else {
                    &mut own.unclear
                },
                line,
            );
            let state = self.leader_state(run);
            if !own.leaders.contains(&state) {
                own.leaders.push(state);
            }
        };
        if let Some(feature) = &run.feature {
            let at = self.place(raws, None, Some(feature));
            for i in &at {
                let line = match at.len() {
                    1 => format!("Run {} is {} on this feature.", run.id, run.status),
                    n => format!("Run {} names a feature that matches {n} worktrees.", run.id),
                };
                add(*i, at.len() == 1, line);
            }
            return;
        }
        let touches: Vec<&Touch> = self
            .holds
            .touches
            .iter()
            .filter(|t| run.session.as_deref() == Some(t.session.as_str()))
            .filter(|t| run.started_at.is_some_and(|start| t.at >= start))
            .collect();
        for touch in &touches {
            let at = self.place(raws, touch.holder.as_deref(), touch.feature.as_deref());
            for i in &at {
                let line = match at.len() {
                    1 => format!(
                        "Run {} is {} and its leader took holds here.",
                        run.id, run.status
                    ),
                    n => format!("Run {} took a hold that matches {n} worktrees.", run.id),
                };
                add(*i, at.len() == 1, line);
            }
        }
        for (i, raw) in raws.iter().enumerate() {
            if touches.is_empty() {
                let line = format!(
                    "Run {} is {} and names no feature, so this may be its worktree.",
                    run.id, run.status
                );
                add(i, false, line);
            } else if run.started_at.is_some_and(|s| self.changed_since(raw, s)) {
                let line = format!(
                    "It changed after run {} started, which is still open.",
                    run.id
                );
                add(i, false, line);
            }
        }
    }

    pub fn resolve(&self, raws: &[RawWorktree]) -> Vec<Ownership> {
        let mut out = vec![Ownership::default(); raws.len()];
        self.apply_holds(raws, &mut out);
        self.apply_sessions(raws, &mut out);
        match &self.runs {
            Ok(runs) => runs
                .iter()
                .for_each(|run| self.apply_run(raws, run, &mut out)),
            Err(why) => out.iter_mut().for_each(|own| {
                own.unclear
                    .push(format!("The run list is unreadable: {why}."))
            }),
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LaneRow {
    pub feature: String,
    pub phase: Option<String>,
    pub mode: Option<String>,
    pub activity: &'static str,
    pub claimed_cells: Vec<String>,
    pub holds: Vec<Hold>,
    pub waiting_on: Option<crate::bee::BeeWaitingOn>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LaneView {
    pub active: Vec<LaneRow>,
    pub unfinished: usize,
    pub error: Option<String>,
}

pub fn lane_view(snapshot: &crate::bee::BeeSnapshot, book: &HoldBook) -> LaneView {
    let mut rows: BTreeMap<String, LaneRow> = BTreeMap::new();
    let blank = |feature: &str| LaneRow {
        feature: feature.to_string(),
        phase: None,
        mode: None,
        activity: "idle",
        claimed_cells: Vec::new(),
        holds: Vec::new(),
        waiting_on: None,
    };
    for placed in &snapshot.phase_board {
        let recorded = snapshot.lanes.iter().find(|l| l.feature == placed.feature);
        let waiting_on = match recorded {
            Some(lane) => lane.waiting_on.clone(),
            None => snapshot.state.as_ref().and_then(|s| s.waiting_on.clone()),
        };
        rows.insert(
            placed.feature.clone(),
            LaneRow {
                phase: placed.phase.clone(),
                mode: placed.mode.clone(),
                waiting_on,
                ..blank(&placed.feature)
            },
        );
    }
    for tree in snapshot.worktrees.iter().filter(|w| w.live) {
        let Some(feature) = tree.feature.as_deref() else {
            continue;
        };
        let row = rows.entry(feature.into()).or_insert_with(|| blank(feature));
        row.activity = "working";
        row.phase = tree.phase.clone().or(row.phase.take());
        row.mode = tree.mode.clone().or(row.mode.take());
    }
    for session in snapshot.sessions.iter().filter(|s| s.live) {
        if let Some(lane) = session.lane.as_deref() {
            rows.entry(lane.into())
                .or_insert_with(|| blank(lane))
                .activity = "working";
        }
    }
    for hold in &book.live {
        let Some(feature) = hold.feature.as_deref() else {
            continue;
        };
        let row = rows.entry(feature.into()).or_insert_with(|| blank(feature));
        row.holds.push(hold.clone());
        match hold.unclear {
            None => row.activity = "working",
            Some(_) if row.activity == "idle" => row.activity = "unconfirmed",
            Some(_) => {}
        }
    }
    let claimed = snapshot.buckets.doing.iter();
    for cell in claimed.filter(|c| c.status == "claimed" && !c.feature.is_empty()) {
        let row = rows
            .entry(cell.feature.clone())
            .or_insert_with(|| blank(&cell.feature));
        row.claimed_cells.push(cell.id.clone());
        if row.activity == "idle" {
            row.activity = "unconfirmed";
        }
    }
    let over = |phase: Option<&str>| matches!(phase, None | Some("idle" | "compounding-complete"));
    let unfinished = rows
        .values()
        .filter(|r| r.activity != "idle" || !over(r.phase.as_deref()))
        .count();
    LaneView {
        active: rows
            .into_values()
            .filter(|r| r.activity != "idle")
            .collect(),
        unfinished,
        error: book.error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bee::read_snapshot;

    fn put(root: &Path, rel: &str, body: Value) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body.to_string()).unwrap();
    }

    fn lanes(view: &LaneView) -> Vec<(&str, &str)> {
        view.active
            .iter()
            .map(|r| (r.feature.as_str(), r.activity))
            .collect()
    }

    #[test]
    fn two_lanes_show_side_by_side_and_ending_one_leaves_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let now = OffsetDateTime::now_utc();
        let stamp = now.format(&Rfc3339).unwrap();
        let hold = |feature: &str, released: Value| {
            serde_json::json!({ "holder": feature, "feature": feature, "cell": format!("{feature}-1"),
                "session": "s", "ttl_seconds": 3600, "mirrored_at": stamp, "released_at": released })
        };
        put(
            root,
            ".bee/state.json",
            serde_json::json!({ "feature": "vimeo", "phase": "swarming" }),
        );
        for feature in ["trash", "web"] {
            let lane = serde_json::json!({ "feature": feature, "phase": "swarming" });
            put(root, &format!(".bee/lanes/{feature}.json"), lane);
        }
        put(
            root,
            HOLDS_FILE,
            serde_json::json!({ "holds": [hold("trash", Value::Null), hold("web", Value::Null)] }),
        );
        let view = lane_view(&read_snapshot(root), &read_holds(root, now));
        assert_eq!(lanes(&view), [("trash", "working"), ("web", "working")]);
        assert_eq!(view.unfinished, 3);

        put(
            root,
            HOLDS_FILE,
            serde_json::json!({ "holds": [hold("trash", stamp.clone().into()), hold("web", Value::Null)] }),
        );
        put(
            root,
            ".bee/cells/dvt-1.json",
            serde_json::json!({ "id": "dvt-1", "feature": "voice", "status": "claimed" }),
        );
        let view = lane_view(&read_snapshot(root), &read_holds(root, now));
        assert_eq!(lanes(&view), [("voice", "unconfirmed"), ("web", "working")]);
    }
}

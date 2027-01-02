use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use waggledance_core::domain::Run;
use waggledance_core::worktree_sweep::git;
use waggledance_core::Engine;

const OPEN: [&str; 3] = ["queued", "working", "blocked"];
pub const NO_LINK: &str = "no linked review evidence";
const SCOPE_NOTE: &str =
    "covers only the cells and commits listed; it does not say the whole run passed or shipped";

fn cell_files(root: &Path) -> Vec<PathBuf> {
    let list = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    let cells = root.join(".bee/cells");
    let archived = list(&cells.join("archive"));
    let mut files = list(&cells);
    files.extend(archived.iter().flat_map(|dir| list(dir)));
    files.retain(|p| p.extension().is_some_and(|x| x == "json"));
    files.sort();
    files
}

fn at(value: Option<&Value>) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value?.as_str()?, &Rfc3339).ok()
}

fn commit_known(root: &Path, commit: &str) -> bool {
    let hex = commit.len() >= 7 && commit.chars().all(|c| c.is_ascii_hexdigit());
    let object = format!("{commit}^{{commit}}");
    hex && git(root, &["cat-file", "-e", &object]).is_ok_and(|out| out.ok)
}

fn latest_evaluation(trace: &Value) -> Option<(&Value, &Value)> {
    let passes = trace.pointer("/acceptance/passes")?.as_array()?;
    passes
        .iter()
        .flat_map(|pass| {
            let list = pass.get("evaluations").and_then(Value::as_array);
            list.into_iter().flatten().map(move |e| (pass, e))
        })
        .max_by_key(|(_, e)| at(e.get("recorded_at")))
}

fn cell_review(root: &Path, cell: &Value) -> Option<Result<Value, Value>> {
    let trace = cell.get("trace")?;
    let judged = trace
        .get("semantic_judge")
        .and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty());
    let found = latest_evaluation(trace);
    if found.is_none() && !judged {
        return None;
    }
    let (id, feature) = (cell["id"].as_str(), cell["feature"].as_str());
    let unlinked = |why: &str| Some(Err(json!({ "cell": id, "feature": feature, "why": why })));
    let Some((pass, evaluation)) = found else {
        return unlinked("the judge record names no commit");
    };
    if id.is_none() || feature.is_none_or(str::is_empty) {
        return unlinked("the record names no cell or no feature");
    }
    let Some(commit) = evaluation["commit"].as_str() else {
        return unlinked("the judge record names no commit");
    };
    if !commit_known(root, commit) {
        return unlinked("the reviewed commit is not in this repository");
    }
    Some(Ok(json!({
        "cell": id,
        "feature": feature,
        "commit": commit,
        "verdict": evaluation["verdict"],
        "recorded_at": evaluation["recorded_at"],
        "review_cell": pass["check_cell"],
    })))
}

pub fn evidence(
    root: &Path,
    session: &str,
    from: OffsetDateTime,
    to: Option<OffsetDateTime>,
) -> Value {
    let (mut linked, mut unlinked) = (Vec::new(), Vec::new());
    for path in cell_files(root) {
        let Some(cell) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        else {
            continue;
        };
        let trace = &cell["trace"];
        let claimed = at(trace.get("claimed_at"));
        let ours = trace["claim_session"].as_str() == Some(session)
            && claimed.is_some_and(|t| t >= from && to.is_none_or(|end| t <= end));
        if !ours {
            continue;
        }
        match cell_review(root, &cell) {
            Some(Ok(row)) => linked.push(row),
            Some(Err(row)) => unlinked.push(row),
            None => {}
        }
    }
    match linked.is_empty() {
        true => json!({ "status": NO_LINK, "linked": [], "unlinked": unlinked }),
        false => json!({
            "status": "linked",
            "scope": SCOPE_NOTE,
            "linked": linked,
            "unlinked": unlinked
        }),
    }
}

pub fn for_run(engine: &Engine, run: &Run) -> Value {
    let none = |why: &str| json!({ "status": NO_LINK, "why": why, "linked": [], "unlinked": [] });
    let Some(project) = engine.get_project(&run.project_id).ok().flatten() else {
        return none("the project of this run is not registered");
    };
    let Some(session) = crate::ownership::run_session(&run.pane_id) else {
        return none("the bee session of this run's leader is not known");
    };
    let Ok(from) = OffsetDateTime::parse(&run.created_at, &Rfc3339) else {
        return none("the start of this run is not readable");
    };
    let to = match OPEN.contains(&run.status.as_str()) {
        true => None,
        false => OffsetDateTime::parse(&run.updated_at, &Rfc3339).ok(),
    };
    evidence(&project.root_path, &session, from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(root: &Path, id: &str, trace: Value) {
        let dir = root.join(".bee/cells");
        std::fs::create_dir_all(&dir).unwrap();
        let mut trace = trace;
        trace["claim_session"] = json!("s");
        trace["claimed_at"] = json!("2027-01-02T09:40:00Z");
        let doc = json!({ "id": id, "feature": "web-trash", "status": "capped", "trace": trace });
        std::fs::write(dir.join(format!("{id}.json")), doc.to_string()).unwrap();
    }

    fn judged(commit: &str) -> Value {
        let evaluation = json!({ "commit": commit, "verdict": "PASS",
                                 "recorded_at": "2027-01-02T09:53:09Z" });
        json!({ "acceptance": { "passes": [
            { "check_cell": "trash-3", "evaluations": [evaluation] }
        ] } })
    }

    #[test]
    fn reviews_link_by_cell_feature_and_commit_and_never_speak_for_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
        for args in [
            &["init", "-q"][..],
            &["commit", "-q", "--allow-empty", "-m", "x"][..],
        ] {
            let out = std::process::Command::new("git")
                .current_dir(root)
                .args(identity)
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        }
        let head = git(root, &["rev-parse", "HEAD"]).unwrap();
        let head = String::from_utf8(head.stdout).unwrap().trim().to_string();
        let from = OffsetDateTime::parse("2027-01-02T09:31:55Z", &Rfc3339).unwrap();

        cell(
            root,
            "trash-9",
            json!({ "semantic_judge": [{ "verdict": "PASS" }] }),
        );
        let none = evidence(root, "s", from, None);
        assert_eq!(none["status"], NO_LINK);
        assert_eq!(none["unlinked"][0]["cell"], "trash-9");

        cell(root, "trash-1", judged(&head));
        cell(root, "trash-2", judged(&head));
        cell(
            root,
            "trash-4",
            judged("59780b1713f76eb8366d3062f43d568f117b1b89"),
        );
        let found = evidence(root, "s", from, None);
        let linked = found["linked"].as_array().unwrap();
        assert_eq!(linked.len(), 2, "{found}");
        assert_eq!(linked[0]["commit"], head.as_str());
        assert_eq!(linked[1]["cell"], "trash-2");
        assert_eq!(found["scope"], SCOPE_NOTE);
        assert_eq!(found["unlinked"].as_array().unwrap().len(), 2);
        assert_eq!(evidence(root, "other", from, None)["status"], NO_LINK);
    }
}

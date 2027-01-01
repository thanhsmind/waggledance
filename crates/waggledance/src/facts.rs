use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use waggledance_core::domain::Project;
use waggledance_core::engine::now_rfc3339;
use waggledance_core::process::{run_with_deadline, RunError};
use waggledance_core::worktree_sweep::git;
use waggledance_core::Engine;

const REMOTE_TIMEOUT: Duration = Duration::from_secs(20);
const REMOTE_CAP: usize = 1024 * 1024;
const REASON_CHARS: usize = 200;
const RUNS_KEPT: usize = 5;

pub fn read(engine: &Engine, project: &Project, remote: bool) -> Value {
    let root = project.root_path.as_path();
    let mut unverified: Vec<String> = Vec::new();
    let local = local_facts(root, &mut unverified);
    let (remote_facts, release) = match remote {
        true => {
            let seen = remote_facts(root, &local, &mut unverified);
            let release = release_facts(root, &seen, &local, &mut unverified);
            (seen, release)
        }
        false => {
            unverified.push(
                "remote branch, remote tags and release were not asked; pass remote to check them"
                    .into(),
            );
            (json!({ "checked": false }), json!({ "checked": false }))
        }
    };
    json!({
        "project": project.id,
        "read_at": now_rfc3339(),
        "version": version_facts(root, &mut unverified),
        "local": local,
        "remote": remote_facts,
        "release": release,
        "runs": run_facts(engine, &project.id, &mut unverified),
        "unverified": unverified,
    })
}

fn git_line(root: &Path, args: &[&str]) -> Option<String> {
    let out = git(root, args).ok().filter(|o| o.ok)?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn local_facts(root: &Path, unverified: &mut Vec<String>) -> Value {
    let Some(head) = git_line(root, &["rev-parse", "--verify", "HEAD"]) else {
        unverified.push("git HEAD could not be read in the project root".into());
        return json!({ "source": "git", "head": null });
    };
    let branch = git_line(root, &["symbolic-ref", "--short", "-q", "HEAD"]);
    let changed = git(root, &["status", "--porcelain"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count());
    if changed.is_none() {
        unverified.push("uncommitted changes could not be counted".into());
    }
    let tag = git_line(root, &["describe", "--tags", "--abbrev=0"]).map(|name| {
        let commit = git_line(root, &["rev-parse", &format!("{name}^{{commit}}")]);
        let since = git_line(root, &["rev-list", "--count", &format!("{name}..HEAD")])
            .and_then(|n| n.parse::<u64>().ok());
        json!({ "name": name, "commit": commit, "commits_since": since })
    });
    json!({
        "source": "git in the project root, read now",
        "branch": branch,
        "head": head,
        "head_committed_at": git_line(root, &["log", "-1", "--format=%cI"]),
        "uncommitted_files": changed,
        "nearest_tag": tag,
        "upstream": upstream_facts(root),
    })
}

fn upstream_facts(root: &Path) -> Value {
    let Some(name) = git_line(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    ) else {
        return Value::Null;
    };
    let counts = git_line(
        root,
        &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
    )
    .and_then(|text| {
        let mut parts = text.split_whitespace().map(|n| n.parse::<u64>().ok());
        Some((parts.next()??, parts.next()??))
    });
    json!({
        "name": name,
        "commit": git_line(root, &["rev-parse", "@{u}"]),
        "ahead": counts.map(|c| c.0),
        "behind": counts.map(|c| c.1),
        "source": "local copy from the last fetch, not the remote itself",
        "fetched_at": fetched_at(root),
    })
}

fn fetched_at(root: &Path) -> Option<String> {
    let path = git_line(root, &["rev-parse", "--git-path", "FETCH_HEAD"])?;
    let at: SystemTime = std::fs::metadata(root.join(path)).ok()?.modified().ok()?;
    time::OffsetDateTime::from(at)
        .format(&time::format_description::well_known::Rfc3339)
        .ok()
}

fn version_facts(root: &Path, unverified: &mut Vec<String>) -> Value {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).ok();
    let toml_at = |name: &str, paths: &[&[&str]]| {
        let doc: toml::Value = toml::from_str(&read(name)?).ok()?;
        paths.iter().find_map(|path| {
            path.iter()
                .try_fold(&doc, |at, key| at.get(key))?
                .as_str()
                .map(str::to_string)
        })
    };
    let found = [
        (
            "Cargo.toml",
            toml_at(
                "Cargo.toml",
                &[
                    &["workspace", "package", "version"],
                    &["package", "version"],
                ],
            ),
        ),
        (
            "package.json",
            read("package.json")
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|doc| doc["version"].as_str().map(str::to_string)),
        ),
        (
            "pyproject.toml",
            toml_at("pyproject.toml", &[&["project", "version"]]),
        ),
        (
            "VERSION",
            read("VERSION")
                .and_then(|text| text.lines().next().map(|l| l.trim().to_string()))
                .filter(|v| !v.is_empty()),
        ),
    ];
    let rows: Vec<Value> = found
        .into_iter()
        .filter_map(|(file, value)| Some(json!({ "file": file, "value": value? })))
        .collect();
    if rows.is_empty() {
        unverified.push("no version is declared in a file this tool reads".into());
    }
    json!({ "source": "files in the working tree, not proof of a release", "declared": rows })
}

fn without_credentials(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let host_end = after
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(after.len());
        rest = match after[..host_end].rfind('@') {
            Some(user) => &after[user + 1..],
            None => after,
        };
    }
    out.push_str(rest);
    out
}

fn ask(root: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GH_PROMPT_DISABLED", "1");
    match run_with_deadline(&mut cmd, None, REMOTE_TIMEOUT, REMOTE_CAP) {
        Ok(out) if out.truncated => Err("the answer was too large".into()),
        Ok(out) if out.ok => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        Ok(out) => Err(without_credentials(out.stderr.trim())
            .chars()
            .take(REASON_CHARS)
            .collect()),
        Err(RunError::Spawn(e)) => Err(format!("could not run {program}: {e}")),
        Err(RunError::Timeout(secs)) => Err(format!("no answer within {secs} s")),
    }
}

fn tag_commit(refs: &[(String, String)], tag: &str) -> Option<String> {
    let plain = format!("refs/tags/{tag}");
    let peeled = format!("{plain}^{{}}");
    [peeled, plain].iter().find_map(|name| {
        refs.iter()
            .find(|(_, r)| r == name)
            .map(|(commit, _)| commit.clone())
    })
}

fn remote_facts(root: &Path, local: &Value, unverified: &mut Vec<String>) -> Value {
    let branch = local["branch"].as_str();
    let branch_ref = branch.map(|b| format!("refs/heads/{b}"));
    let mut args = vec!["ls-remote", "--sort=-version:refname", "origin", "HEAD"];
    args.extend(branch_ref.as_deref());
    args.push("refs/tags/*");
    let text = match ask(root, "git", &args) {
        Ok(text) => text,
        Err(why) => {
            unverified.push(format!("remote could not be read: {why}"));
            return json!({ "checked": false, "error": why });
        }
    };
    let refs: Vec<(String, String)> = text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(commit, name)| (commit.to_string(), name.to_string()))
        .collect();
    let commit_of = |name: &str| refs.iter().find(|(_, r)| r == name).map(|(c, _)| c.clone());
    let newest = refs
        .iter()
        .filter_map(|(_, r)| r.strip_prefix("refs/tags/"))
        .find(|t| !t.ends_with("^{}"))
        .map(|t| json!({ "name": t, "commit": tag_commit(&refs, t) }));
    let on_branch = branch_ref.as_deref().and_then(commit_of);
    let local_tag = local["nearest_tag"]["name"]
        .as_str()
        .map(|t| json!({ "name": t, "commit": tag_commit(&refs, t) }));
    json!({
        "checked": true,
        "source": "git ls-remote origin, asked now",
        "default_head": commit_of("HEAD"),
        "branch": branch,
        "branch_commit": on_branch,
        "branch_matches_local_head": on_branch.as_deref().map(|c| Some(c) == local["head"].as_str()),
        "highest_tag": newest,
        "nearest_local_tag": local_tag,
    })
}

fn release_facts(
    root: &Path,
    remote: &Value,
    local: &Value,
    unverified: &mut Vec<String>,
) -> Value {
    let fields = "tagName,publishedAt,isDraft,isPrerelease,url";
    let doc = ask(root, "gh", &["release", "view", "--json", fields]).and_then(|text| {
        serde_json::from_str::<Value>(&text).map_err(|e| format!("unreadable answer: {e}"))
    });
    let doc = match doc {
        Ok(doc) => doc,
        Err(why) => {
            unverified.push(format!("release could not be confirmed: {why}"));
            return json!({ "checked": false, "error": why });
        }
    };
    let tag = doc["tagName"].as_str().unwrap_or_default();
    let commit = [&remote["highest_tag"], &remote["nearest_local_tag"]]
        .iter()
        .find(|t| t["name"].as_str() == Some(tag))
        .and_then(|t| t["commit"].as_str().map(str::to_string));
    if commit.is_none() {
        unverified.push(format!("the commit of release tag {tag} was not resolved"));
    }
    json!({
        "checked": true,
        "source": "gh release view (latest release), asked now",
        "tag": tag,
        "published_at": doc["publishedAt"],
        "draft": doc["isDraft"],
        "prerelease": doc["isPrerelease"],
        "url": doc["url"],
        "commit": commit,
        "is_local_head": commit.as_deref().map(|c| Some(c) == local["head"].as_str()),
    })
}

fn run_facts(engine: &Engine, project: &str, unverified: &mut Vec<String>) -> Value {
    let runs = match engine.list_runs(project, RUNS_KEPT) {
        Ok(runs) => runs,
        Err(e) => {
            unverified.push(format!("runs could not be read: {e}"));
            return Value::Null;
        }
    };
    let rows: Vec<Value> = runs
        .iter()
        .map(|r| {
            let mut full = json!({});
            crate::verification::decorate(engine, r, &mut full);
            json!({
                "run_id": r.id,
                "status": r.status,
                "verification": full["verification"],
                "updated_at": r.updated_at,
                "task_summary": crate::mcp::task_summary(&r.task),
            })
        })
        .collect();
    json!({
        "source": "waggledance registry; a done run is the leader's word until it is verified",
        "latest": rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use waggledance_core::{Config, SqliteStore};

    fn sh(root: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn project_with_remote() -> (tempfile::TempDir, Engine, Project) {
        let dir = tempfile::tempdir().unwrap();
        let (bare, root) = (dir.path().join("remote.git"), dir.path().join("work"));
        std::fs::create_dir_all(&root).unwrap();
        sh(
            dir.path(),
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
        );
        sh(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("VERSION"), "1.2.0\n").unwrap();
        sh(&root, &["add", "."]);
        sh(&root, &["commit", "-q", "-m", "one"]);
        sh(&root, &["tag", "-a", "v1.2.0", "-m", "v1.2.0"]);
        sh(&root, &["remote", "add", "origin", &bare.to_string_lossy()]);
        sh(&root, &["push", "-q", "origin", "main", "v1.2.0"]);
        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        let project = engine.ensure_project(&root, Some("demo")).unwrap();
        (dir, engine, project)
    }

    #[test]
    fn local_and_remote_are_told_apart_when_a_commit_is_not_pushed() {
        let (_dir, engine, project) = project_with_remote();
        sh(
            &project.root_path,
            &["commit", "-q", "--allow-empty", "-m", "two"],
        );
        let near = read(&engine, &project, false);
        assert_eq!(near["remote"]["checked"], false);
        assert_eq!(near["release"]["checked"], false);
        assert_eq!(near["local"]["nearest_tag"]["name"], "v1.2.0");
        assert_eq!(near["local"]["nearest_tag"]["commits_since"], 1);
        assert_eq!(near["version"]["declared"][0]["value"], "1.2.0");
        assert!(near["unverified"][0].as_str().unwrap().contains("remote"));

        let mut unverified = Vec::new();
        let local = local_facts(&project.root_path, &mut unverified);
        let far = remote_facts(&project.root_path, &local, &mut unverified);
        assert_eq!(far["checked"], true, "{far}");
        assert_eq!(far["branch_matches_local_head"], false);
        assert_eq!(far["highest_tag"]["name"], "v1.2.0");
        assert_eq!(
            far["highest_tag"]["commit"], local["nearest_tag"]["commit"],
            "an annotated tag resolves to its commit"
        );
        assert!(engine.list_runs(&project.id, 10).unwrap().is_empty());
    }

    #[test]
    fn a_folder_without_git_says_what_it_could_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut unverified = Vec::new();
        let local = local_facts(dir.path(), &mut unverified);
        assert_eq!(local["head"], Value::Null);
        assert_eq!(unverified.len(), 1);
    }

    #[test]
    fn credentials_never_leave_in_an_error() {
        assert_eq!(
            without_credentials("unable to access 'https://me:tok@host.example/a.git/': no"),
            "unable to access 'https://host.example/a.git/': no"
        );
        assert_eq!(without_credentials("plain a@b text"), "plain a@b text");
    }
}

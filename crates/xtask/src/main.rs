mod fingerprint;

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

const RECORD: &str = "release-fingerprint.json";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("run git")?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}

fn workspace_version(manifest: &str) -> Result<String> {
    let mut in_section = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_section = line == "[workspace.package]";
        } else if in_section {
            if let Some(rest) = line.strip_prefix("version") {
                let value = rest.trim_start().strip_prefix('=').map(str::trim);
                if let Some(v) = value.and_then(|v| v.strip_prefix('"')) {
                    if let Some(end) = v.find('"') {
                        return Ok(v[..end].to_string());
                    }
                }
            }
        }
    }
    bail!("Cargo.toml has no [workspace.package] version")
}

struct Current {
    version: String,
    files: Vec<String>,
    hash: String,
}

fn current(root: &Path) -> Result<Current> {
    let listing = git(root, &["ls-tree", "-r", "--name-only", "HEAD"])?;
    let paths: Vec<String> = String::from_utf8_lossy(&listing)
        .lines()
        .map(str::to_string)
        .collect();
    let blob = |p: &str| git(root, &["cat-file", "blob", &format!("HEAD:{p}")]).ok();
    let files = fingerprint::surface(&paths, &blob);
    let mut contents = Vec::new();
    for path in &files {
        let bytes = blob(path).with_context(|| format!("read {path} at HEAD"))?;
        contents.push((path.clone(), bytes));
    }
    let manifest = blob("Cargo.toml").context("read Cargo.toml at HEAD")?;
    Ok(Current {
        version: workspace_version(&String::from_utf8_lossy(&manifest))?,
        hash: fingerprint::digest(&contents),
        files,
    })
}

fn recorded(root: &Path) -> Result<Option<(String, String)>> {
    let path = root.join(RECORD);
    if !path.exists() {
        return Ok(None);
    }
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)
        .with_context(|| format!("parse {RECORD}"))?;
    let field = |k: &str| value.get(k).and_then(|v| v.as_str()).map(str::to_string);
    match (field("version"), field("shipped")) {
        (Some(v), Some(s)) => Ok(Some((v, s))),
        _ => bail!("{RECORD} lacks version or shipped"),
    }
}

fn prefix(hash: &str) -> &str {
    &hash[..hash.len().min(12)]
}

fn release_check(update: bool) -> Result<()> {
    let root = root();
    let now = current(&root)?;
    let rec = recorded(&root)?;
    if update {
        if let Some((v, s)) = &rec {
            if *v == now.version && *s != now.hash {
                bail!(
                    "{RECORD} already records {v} as {}; the shipped surface is now {}: bump the version first",
                    prefix(s),
                    prefix(&now.hash)
                );
            }
        }
        let body = serde_json::json!({
            "version": now.version,
            "shipped": now.hash,
            "files": now.files,
        });
        std::fs::write(
            root.join(RECORD),
            serde_json::to_string_pretty(&body)? + "\n",
        )?;
        println!(
            "release-check: recorded {} {}",
            now.version,
            prefix(&now.hash)
        );
        return Ok(());
    }
    let Some((v, s)) = rec else {
        bail!(
            "{RECORD} is missing: run `cargo xtask release-check --update` after committing {}",
            now.version
        );
    };
    if v != now.version {
        bail!(
            "{RECORD} records version {v} but Cargo.toml says {}: run `cargo xtask release-check --update` after committing the bump",
            now.version
        );
    }
    if s != now.hash {
        bail!(
            "the shipped surface changed under unchanged version {v}: recorded {} but HEAD is {}; bump the version, commit, then run `cargo xtask release-check --update`",
            prefix(&s),
            prefix(&now.hash)
        );
    }
    println!(
        "release-check: {} — shipped surface ({} files) matches",
        now.version,
        now.files.len()
    );
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("release-check") => match args.next().as_deref() {
            None => release_check(false),
            Some("--update") => release_check(true),
            Some(other) => Err(anyhow::anyhow!("unknown flag {other}")),
        },
        _ => Err(anyhow::anyhow!(
            "usage: cargo xtask release-check [--update]"
        )),
    };
    if let Err(e) = result {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_version_matches_workspace_version() {
        let root = root();
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let (version, _) = recorded(&root)
            .unwrap()
            .expect("release-fingerprint.json exists");
        assert_eq!(version, workspace_version(&manifest).unwrap());
    }
}

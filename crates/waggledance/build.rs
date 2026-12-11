#[path = "../xtask/src/fingerprint.rs"]
mod fingerprint;

use std::path::{Path, PathBuf};
use std::process::Command;

fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, root, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn listing(root: &Path) -> Vec<String> {
    let git = Command::new("git")
        .args(["ls-files"])
        .current_dir(root)
        .output();
    if let Ok(out) = git {
        if out.status.success() {
            return String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .collect();
        }
    }
    let mut out = vec!["Cargo.toml".to_string(), "Cargo.lock".to_string()];
    walk(&root.join("crates"), root, &mut out);
    out
}

fn compute(root: &Path) -> Option<(String, Vec<String>)> {
    let paths = listing(root);
    let read = |p: &str| std::fs::read(root.join(p)).ok();
    let files = fingerprint::surface(&paths, &read);
    if files.is_empty() {
        return None;
    }
    let mut contents = Vec::new();
    for path in &files {
        contents.push((path.clone(), read(path)?));
    }
    Some((fingerprint::digest(&contents), files))
}

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let root = PathBuf::from(manifest).join("../..");
    match compute(&root) {
        Some((hash, files)) => {
            println!("cargo:rustc-env=WAGGLEDANCE_SOURCE_FINGERPRINT={hash}");
            for file in files {
                println!("cargo:rerun-if-changed=../../{file}");
            }
        }
        None => println!("cargo:rustc-env=WAGGLEDANCE_SOURCE_FINGERPRINT=unknown"),
    }
    println!("cargo:rerun-if-changed=../../Cargo.lock");
}

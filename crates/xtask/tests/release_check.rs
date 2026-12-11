use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=release-check",
            "-c",
            "user.email=release-check@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(root: &Path, message: &str) {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", message]);
}

fn manifest(version: &str) -> String {
    format!(
        "[workspace]\nresolver = \"2\"\nmembers = [\"crates/xtask\"]\n\n\
         [workspace.package]\nversion = \"{version}\"\nedition = \"2021\"\nlicense = \"MIT\"\n\
         authors = [\"t\"]\nrepository = \"https://example.invalid\"\n\n\
         [workspace.dependencies]\nsha2 = \"0.10\"\n\
         serde_json = {{ version = \"1\", features = [\"preserve_order\"] }}\nanyhow = \"1\"\n"
    )
}

fn workspace(root: &Path) -> PathBuf {
    let real = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lock = std::fs::read_to_string(real.join("../../Cargo.lock")).unwrap();
    write(root, "Cargo.toml", &manifest("0.1.0"));
    write(root, "Cargo.lock", &lock);
    write(root, ".gitignore", "/target\n");
    for rel in ["Cargo.toml", "src/main.rs", "src/fingerprint.rs"] {
        let body = std::fs::read_to_string(real.join(rel)).unwrap();
        write(root, &format!("crates/xtask/{rel}"), &body);
    }
    write(
        root,
        "crates/app/Cargo.toml",
        "[package]\nname = \"app\"\nversion.workspace = true\n",
    );
    write(
        root,
        "crates/app/src/main.rs",
        "const DOC: &str = include_str!(\"../../../docs/x.md\");\nfn main() { println!(\"{DOC}\"); }\n",
    );
    write(root, "docs/x.md", "included\n");
    write(root, "docs/y.md", "not included\n");
    let built = Command::new(env!("CARGO"))
        .args(["build", "--offline", "--quiet", "-p", "xtask"])
        .env("CARGO_TARGET_DIR", root.join("target"))
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "build scratch xtask: {}",
        String::from_utf8_lossy(&built.stderr)
    );
    git(root, &["init", "-q"]);
    commit(root, "initial");
    root.join("target/debug/xtask")
}

fn run(xtask: &Path, root: &Path, update: bool) -> Output {
    let mut cmd = Command::new(xtask);
    cmd.arg("release-check").current_dir(root);
    if update {
        cmd.arg("--update");
    }
    cmd.output().unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn record(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(root.join("release-fingerprint.json")).unwrap()).unwrap()
}

#[test]
fn release_check_refuses_a_changed_surface_until_the_version_is_bumped() {
    let root = std::env::temp_dir().join(format!("xtask-release-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let _scratch = Scratch(root.clone());
    let xtask = workspace(&root);

    let missing = run(&xtask, &root, false);
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("is missing"),
        "{}",
        stderr(&missing)
    );

    assert!(run(&xtask, &root, true).status.success());
    let first = record(&root);
    assert_eq!(first["version"], "0.1.0");
    assert_eq!(
        first["files"],
        serde_json::json!([
            "Cargo.lock",
            "Cargo.toml",
            "crates/app/Cargo.toml",
            "crates/app/src/main.rs",
            "docs/x.md"
        ])
    );
    commit(&root, "record 0.1.0");
    assert!(run(&xtask, &root, false).status.success());

    write(&root, "crates/app/tests/it.rs", "#[test]\nfn t() {}\n");
    write(&root, "crates/app/testdata/f.json", "{}\n");
    write(&root, "docs/y.md", "still not included, edited\n");
    commit(&root, "test-only and docs change");
    let unchanged = run(&xtask, &root, false);
    assert!(unchanged.status.success(), "{}", stderr(&unchanged));

    write(&root, "crates/app/src/extra.rs", "pub fn f() {}\n");
    let uncommitted = run(&xtask, &root, false);
    assert!(
        uncommitted.status.success(),
        "an uncommitted file is not HEAD: {}",
        stderr(&uncommitted)
    );
    commit(&root, "src change under 0.1.0");
    let changed = run(&xtask, &root, false);
    assert!(!changed.status.success());
    assert!(
        stderr(&changed).contains("changed under unchanged version 0.1.0"),
        "{}",
        stderr(&changed)
    );

    let refused = run(&xtask, &root, true);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("bump the version first"),
        "{}",
        stderr(&refused)
    );
    assert_eq!(record(&root), first);

    write(&root, "docs/x.md", "included, edited\n");
    commit(&root, "included doc change");
    write(&root, "Cargo.toml", &manifest("0.1.1"));
    commit(&root, "bump 0.1.1");
    let stale = run(&xtask, &root, false);
    assert!(!stale.status.success());
    assert!(
        stderr(&stale).contains("records version 0.1.0 but Cargo.toml says 0.1.1"),
        "{}",
        stderr(&stale)
    );

    assert!(run(&xtask, &root, true).status.success());
    let second = record(&root);
    assert_eq!(second["version"], "0.1.1");
    assert_ne!(second["shipped"], first["shipped"]);
    let passing = run(&xtask, &root, false);
    assert!(passing.status.success(), "{}", stderr(&passing));
    assert!(String::from_utf8_lossy(&passing.stdout).contains("0.1.1"));
}

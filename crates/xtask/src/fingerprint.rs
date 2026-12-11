use sha2::{Digest, Sha256};

fn excluded_segment(path: &str) -> bool {
    path.split('/').any(|s| s == "tests" || s == "testdata")
}

fn is_shipped(path: &str) -> bool {
    if excluded_segment(path) {
        return false;
    }
    if path == "Cargo.toml" || path == "Cargo.lock" {
        return true;
    }
    let mut parts = path.splitn(3, '/');
    let (Some("crates"), Some(krate), Some(rest)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if krate == "xtask" {
        return false;
    }
    rest == "Cargo.toml" || rest == "build.rs" || rest.starts_with("src/")
}

pub fn shipped(paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| is_shipped(p)).cloned().collect()
}

fn normalize(dir: &str, target: &str) -> Option<String> {
    let mut out: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            s => out.push(s),
        }
    }
    Some(out.join("/"))
}

pub fn include_targets(rel: &str, text: &str) -> Vec<String> {
    let dir = rel.rsplit_once('/').map_or("", |(d, _)| d);
    let mut found = Vec::new();
    for macro_name in ["include_str!", "include_bytes!"] {
        let mut rest = text;
        while let Some(at) = rest.find(macro_name) {
            rest = &rest[at + macro_name.len()..];
            let Some(args) = rest.trim_start().strip_prefix('(') else {
                continue;
            };
            let Some(lit) = args.trim_start().strip_prefix('"') else {
                continue;
            };
            let Some(end) = lit.find('"') else {
                continue;
            };
            let Some(path) = normalize(dir, &lit[..end]) else {
                continue;
            };
            if !excluded_segment(&path) {
                found.push(path);
            }
        }
    }
    found
}

pub fn surface(paths: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Vec<String> {
    let mut out = shipped(paths);
    let sources: Vec<String> = out.iter().filter(|p| p.ends_with(".rs")).cloned().collect();
    for src in sources {
        let Some(bytes) = read(&src) else { continue };
        out.extend(include_targets(&src, &String::from_utf8_lossy(&bytes)));
    }
    out.sort();
    out.dedup();
    out
}

pub fn digest(files: &[(String, Vec<u8>)]) -> String {
    let mut sorted: Vec<&(String, Vec<u8>)> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    for (path, bytes) in sorted {
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(bytes);
        hasher.update([0]);
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn shipped_keeps_manifests_lockfile_src_and_build_scripts_only() {
        let listing = strings(&[
            "Cargo.toml",
            "Cargo.lock",
            "README.md",
            "docs/x.md",
            "crates/app/Cargo.toml",
            "crates/app/build.rs",
            "crates/app/src/main.rs",
            "crates/app/src/deep/mod.rs",
            "crates/app/src/tests/helper.rs",
            "crates/app/src/fixtures/testdata/a.json",
            "crates/app/tests/it.rs",
            "crates/app/testdata/fixture.json",
            "crates/app/benches/b.rs",
            "crates/app/README.md",
            "crates/xtask/Cargo.toml",
            "crates/xtask/src/main.rs",
            "crates/xtask/src/fingerprint.rs",
            "nested/Cargo.toml",
        ]);
        assert_eq!(
            shipped(&listing),
            strings(&[
                "Cargo.toml",
                "Cargo.lock",
                "crates/app/Cargo.toml",
                "crates/app/build.rs",
                "crates/app/src/main.rs",
                "crates/app/src/deep/mod.rs",
            ])
        );
    }

    #[test]
    fn include_targets_resolve_relative_to_the_including_file() {
        let text = r#"
            const A: &str = include_str!("../../../docs/x.md");
            const B: &[u8] = include_bytes! ( "asset.bin" );
            const C: &str = include_str!("./sub/../near.txt");
            const D: &str = include_str!("../testdata/fixture.json");
            const E: &str = include_str!("../../../../outside.md");
            const F: &str = include_str!(concat!("../", "x.md"));
        "#;
        assert_eq!(
            include_targets("crates/waggledance/src/a.rs", text),
            strings(&[
                "docs/x.md",
                "crates/waggledance/src/near.txt",
                "crates/waggledance/src/asset.bin",
            ])
        );
    }

    #[test]
    fn surface_adds_include_targets_from_shipped_sources_and_dedups() {
        let listing = strings(&[
            "Cargo.toml",
            "crates/app/src/a.rs",
            "crates/app/src/b.rs",
            "crates/app/tests/t.rs",
            "docs/x.md",
            "docs/y.md",
        ]);
        let read = |p: &str| -> Option<Vec<u8>> {
            match p {
                "crates/app/src/a.rs" => Some(b"include_str!(\"../../../docs/x.md\")".to_vec()),
                "crates/app/src/b.rs" => Some(b"include_str!(\"../../../docs/x.md\")".to_vec()),
                "crates/app/tests/t.rs" => Some(b"include_str!(\"../../../docs/y.md\")".to_vec()),
                _ => None,
            }
        };
        assert_eq!(
            surface(&listing, &read),
            strings(&[
                "Cargo.toml",
                "crates/app/src/a.rs",
                "crates/app/src/b.rs",
                "docs/x.md",
            ])
        );
    }

    #[test]
    fn digest_ignores_input_order_and_sees_one_changed_byte() {
        let a = ("Cargo.toml".to_string(), b"[workspace]\n".to_vec());
        let b = (
            "crates/app/src/main.rs".to_string(),
            b"fn main() {}\n".to_vec(),
        );
        let c = ("Cargo.lock".to_string(), b"version = 4\n".to_vec());
        let base = digest(&[a.clone(), b.clone(), c.clone()]);
        assert_eq!(base.len(), 64);
        assert_eq!(base, digest(&[c.clone(), a.clone(), b.clone()]));
        assert_eq!(base, digest(&[b.clone(), c.clone(), a.clone()]));
        let mut flipped = b.clone();
        flipped.1[3] ^= 1;
        assert_ne!(base, digest(&[a.clone(), flipped, c.clone()]));
        let renamed = ("crates/app/src/lib.rs".to_string(), b.1.clone());
        assert_ne!(base, digest(&[a, renamed, c]));
    }

    #[test]
    fn digest_separates_path_from_bytes() {
        let joined = digest(&[("ab".to_string(), b"c".to_vec())]);
        let split = digest(&[("a".to_string(), b"bc".to_vec())]);
        assert_ne!(joined, split);
    }
}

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

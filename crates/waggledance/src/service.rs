use anyhow::{bail, Context, Result};
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub name: String,
    pub main_pid: u32,
    pub prevents_75: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedShow {
    loaded: bool,
    main_pid: u32,
    env_home: Option<String>,
    prevents_75: bool,
}

pub fn unit_name() -> String {
    std::env::var("WAGGLEDANCE_SYSTEMD_UNIT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "waggledance.service".to_string())
}

fn split_env_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn parse_unit_env_home(raw: &str) -> Option<String> {
    split_env_tokens(raw)
        .into_iter()
        .filter_map(|tok| tok.strip_prefix("HOME=").map(str::to_string))
        .next_back()
}

fn parse_show(output: &str) -> ParsedShow {
    let mut loaded = false;
    let mut main_pid = 0;
    let mut env_home = None;
    let mut prevents_75 = false;

    for line in output.lines() {
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "LoadState" => loaded = val.trim() == "loaded",
            "MainPID" => main_pid = val.trim().parse::<u32>().unwrap_or(0),
            "Environment" => env_home = parse_unit_env_home(val),
            "RestartPreventExitStatus" => {
                prevents_75 = val.split_whitespace().any(|tok| tok == "75");
            }
            _ => {}
        }
    }

    ParsedShow {
        loaded,
        main_pid,
        env_home,
        prevents_75,
    }
}

fn parse_show_environment_home(output: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.strip_prefix("HOME=").map(str::to_string))
}

fn resolve_managed(
    unit_name: String,
    show_output: &str,
    cli_home: &str,
    manager_env_output: Option<&str>,
) -> Option<Unit> {
    let parsed = parse_show(show_output);
    if !parsed.loaded {
        return None;
    }
    let unit_home = match parsed.env_home {
        Some(h) => h,
        None => parse_show_environment_home(manager_env_output?)?,
    };
    if unit_home != cli_home {
        return None;
    }
    Some(Unit {
        name: unit_name,
        main_pid: parsed.main_pid,
        prevents_75: parsed.prevents_75,
    })
}

#[cfg(target_os = "linux")]
pub fn managed() -> Option<Unit> {
    let cli_home = std::env::var("HOME").ok().filter(|s| !s.is_empty())?;
    let name = unit_name();
    let show = Command::new("systemctl")
        .args([
            "--user",
            "show",
            &name,
            "-p",
            "LoadState",
            "-p",
            "MainPID",
            "-p",
            "Environment",
            "-p",
            "RestartPreventExitStatus",
        ])
        .output()
        .ok()?;
    if !show.status.success() {
        return None;
    }
    let show_stdout = String::from_utf8_lossy(&show.stdout);
    let parsed = parse_show(&show_stdout);
    if !parsed.loaded {
        return None;
    }
    let manager_env = if parsed.env_home.is_none() {
        let env_out = Command::new("systemctl")
            .args(["--user", "show-environment"])
            .output()
            .ok()?;
        if !env_out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&env_out.stdout).into_owned())
    } else {
        None
    };
    resolve_managed(name, &show_stdout, &cli_home, manager_env.as_deref())
}

#[cfg(not(target_os = "linux"))]
pub fn managed() -> Option<Unit> {
    None
}

#[cfg(target_os = "linux")]
fn run_systemctl(args: &[&str]) -> Result<()> {
    let out = Command::new("systemctl")
        .args(args)
        .output()
        .with_context(|| format!("failed to run systemctl {}", args.join(" ")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!(
            "systemctl {} failed ({}): {}",
            args.join(" "),
            out.status,
            stderr.trim()
        );
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn run_systemctl(_args: &[&str]) -> Result<()> {
    bail!("systemd user units are only supported on Linux")
}

pub fn restart_unit(name: &str) -> Result<()> {
    run_systemctl(&["--user", "restart", name])
}

pub fn stop_unit(name: &str) -> Result<()> {
    run_systemctl(&["--user", "stop", name])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_unit_with_matching_env_home_and_prevents_75() {
        let show = "\
LoadState=loaded
MainPID=4242
Environment=FOO=bar HOME=/home/alice
RestartPreventExitStatus=75
";
        let unit = resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            None,
        )
        .expect("should be managed");
        assert_eq!(unit.name, "waggledance.service");
        assert_eq!(unit.main_pid, 4242);
        assert!(unit.prevents_75);
    }

    #[test]
    fn not_found_unit_returns_none() {
        let show = "\
LoadState=not-found
MainPID=0
Environment=
RestartPreventExitStatus=
";
        assert!(resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            Some("HOME=/home/alice\n"),
        )
        .is_none());
    }

    #[test]
    fn absent_unit_env_home_falls_back_to_manager_environment() {
        let show = "\
LoadState=loaded
MainPID=100
Environment=RUST_LOG=info
RestartPreventExitStatus=1 75
";
        let mgr_env = "PATH=/usr/bin\nHOME=/home/alice\n";
        let unit = resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            Some(mgr_env),
        )
        .expect("should fall back to manager HOME");
        assert_eq!(unit.main_pid, 100);
        assert!(unit.prevents_75);
    }

    #[test]
    fn mismatched_home_returns_none() {
        let show = "\
LoadState=loaded
MainPID=100
Environment=
RestartPreventExitStatus=75
";
        let mgr_env = "HOME=/home/alice\n";
        assert!(resolve_managed(
            "waggledance.service".into(),
            show,
            "/tmp/scratch-home",
            Some(mgr_env),
        )
        .is_none());
    }

    #[test]
    fn quoted_env_home_with_spaces_is_parsed() {
        let show = "\
LoadState=loaded
MainPID=99
Environment=\"HOME=/tmp/my home\" OTHER=1
RestartPreventExitStatus=
";
        let unit = resolve_managed(
            "waggledance.service".into(),
            show,
            "/tmp/my home",
            None,
        )
        .expect("should parse quoted HOME");
        assert!(!unit.prevents_75);
    }

    #[test]
    fn restart_prevent_exit_status_without_75() {
        let show = "\
LoadState=loaded
MainPID=10
Environment=HOME=/home/alice
RestartPreventExitStatus=1 2 750
";
        let unit = resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            None,
        )
        .unwrap();
        assert!(!unit.prevents_75);
    }

    #[test]
    fn missing_load_state_returns_none() {
        let show = "\
MainPID=4242
Environment=HOME=/home/alice
RestartPreventExitStatus=75
";
        assert!(resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            None,
        )
        .is_none());
    }

    #[test]
    fn loaded_unit_with_zero_main_pid_yields_unit_with_main_pid_zero() {
        let show = "\
LoadState=loaded
MainPID=0
Environment=HOME=/home/alice
RestartPreventExitStatus=75
";
        let unit = resolve_managed(
            "waggledance.service".into(),
            show,
            "/home/alice",
            None,
        )
        .expect("loaded unit with MainPID=0 should still be managed");
        assert_eq!(unit.name, "waggledance.service");
        assert_eq!(unit.main_pid, 0);
        assert!(unit.prevents_75);
    }
}

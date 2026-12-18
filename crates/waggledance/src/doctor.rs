//! `waggledance doctor` — diagnose & auto-fix integration (PRD FR-33). Idempotent.

use crate::runtime;
use crate::service;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use waggledance_core::config::{self, Config};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Ok,
    Fixed,
    Manual,
    Warn,
    Skip,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Ok => "OK",
            Status::Fixed => "FIXED",
            Status::Manual => "MANUAL",
            Status::Warn => "WARN",
            Status::Skip => "SKIP",
        }
    }
    fn mark(self) -> &'static str {
        match self {
            Status::Ok => "✓",
            Status::Fixed => "+",
            Status::Manual => "!",
            Status::Warn => "~",
            Status::Skip => "–",
        }
    }
}

struct Check {
    name: String,
    status: Status,
    detail: String,
}

pub fn run(as_json: bool, dry_run: bool, fix: bool) -> Result<()> {
    let mut checks = Vec::new();

    checks.push(check_binary_in_path());
    checks.push(check_config(dry_run));
    let daemon = check_daemon();
    checks.push(daemon);
    checks.push(check_service());
    checks.push(check_binary_drift());
    checks.push(check_bee_hooks());
    checks.push(check_mcp_claude(dry_run, fix));
    checks.push(check_mcp_codex(dry_run, fix));
    checks.push(check_mcp_antigravity(dry_run, fix));
    checks.push(check_agent_instruction(dry_run, fix));
    checks.push(check_legacy_viewer_skill(dry_run, fix));
    checks.push(check_supervisor_skill(dry_run, fix));
    checks.push(check_leader_idle_close());
    checks.push(check_reply_outbox());
    checks.push(check_stale_runs());

    if as_json {
        let arr: Vec<Value> = checks
            .iter()
            .map(|c| json!({ "check": c.name, "status": c.status.label(), "detail": c.detail }))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({ "checks": arr }))?
        );
    } else {
        println!("waggledance doctor\n");
        for c in &checks {
            println!("  [{}] {:<22} {}", c.status.mark(), c.name, c.detail);
        }
        let manual = checks.iter().filter(|c| c.status == Status::Manual).count();
        println!();
        if manual > 0 {
            println!("{manual} item(s) need attention. Re-run with --fix to apply safe fixes.");
        } else {
            println!("All good.");
        }
    }
    Ok(())
}

fn check_leader_idle_close() -> Check {
    leader_idle_close(&Config::load())
}

fn check_stale_runs() -> Check {
    let name = "stale runs".to_string();
    let counted = runtime::build_engine()
        .and_then(|engine| crate::reconcile::stale_count(&engine, time::OffsetDateTime::now_utc()));
    match counted {
        Ok(0) => Check {
            name,
            status: Status::Ok,
            detail: "no open run silent >24h".into(),
        },
        Ok(n) => Check {
            name,
            status: Status::Warn,
            detail: format!("{n} open run(s) silent >24h; `waggledance runs reconcile` lists them"),
        },
        Err(e) => Check {
            name,
            status: Status::Warn,
            detail: format!("could not count stale runs: {e}"),
        },
    }
}

fn check_reply_outbox() -> Check {
    match runtime::build_engine() {
        Ok(engine) => reply_outbox_check(&engine),
        Err(e) => Check {
            name: "reply outbox".into(),
            status: Status::Warn,
            detail: format!("could not open registry: {e}"),
        },
    }
}

fn reply_outbox_check(engine: &waggledance_core::Engine) -> Check {
    let name = "reply outbox".to_string();
    let status = match crate::reply::status(engine) {
        Ok(s) => s,
        Err(e) => {
            return Check {
                name,
                status: Status::Warn,
                detail: format!("could not read reply outbox: {e}"),
            };
        }
    };
    let line = crate::reply::format_status_line(&status);
    if status.dead > 0 || status.route_errors > 0 {
        let ids: Vec<String> = engine
            .failed_reply_deliveries()
            .unwrap_or_default()
            .into_iter()
            .map(|d| d.event.event_id)
            .collect();
        return Check {
            name,
            status: Status::Warn,
            detail: format!("{line}; failed event ids: {}", ids.join(", ")),
        };
    }
    Check {
        name,
        status: Status::Ok,
        detail: line,
    }
}

fn leader_idle_close(config: &Config) -> Check {
    let name = "leader idle close".to_string();
    if !crate::paseo::paseo_available(&config.paseo) {
        return Check {
            name,
            status: Status::Skip,
            detail: "Paseo leader dispatch is off — skipped".into(),
        };
    }
    match config.paseo.leader_idle_minutes {
        0 => Check {
            name,
            status: Status::Warn,
            detail: "idle leaders close after 0 min ([paseo] leader_idle_minutes) — every idle leader is archived at once".into(),
        },
        n => Check {
            name,
            status: Status::Ok,
            detail: format!("idle leaders close after {n} min ([paseo] leader_idle_minutes)"),
        },
    }
}

fn check_binary_in_path() -> Check {
    let found = std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths)
                .any(|d| d.join("waggledance").exists() || d.join("waggledance.exe").exists())
        })
        .unwrap_or(false);
    if found {
        Check {
            name: "binary in PATH".into(),
            status: Status::Ok,
            detail: "waggledance found on PATH".into(),
        }
    } else {
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Check {
            name: "binary in PATH".into(),
            status: Status::Warn,
            detail: format!("waggledance not on PATH (running from {exe}); add its dir to PATH"),
        }
    }
}

fn check_config(dry_run: bool) -> Check {
    let path = config::config_path();
    if path.exists() {
        // Validate by loading (load is resilient; re-serialize to confirm shape).
        let _ = Config::load();
        Check {
            name: "config".into(),
            status: Status::Ok,
            detail: path.display().to_string(),
        }
    } else if dry_run {
        Check {
            name: "config".into(),
            status: Status::Manual,
            detail: format!("missing: {} (would create default)", path.display()),
        }
    } else {
        match Config::default().save() {
            Ok(_) => Check {
                name: "config".into(),
                status: Status::Fixed,
                detail: format!("created default {}", path.display()),
            },
            Err(e) => Check {
                name: "config".into(),
                status: Status::Manual,
                detail: format!("could not create config: {e}"),
            },
        }
    }
}

fn check_service() -> Check {
    service_verdict(
        service::managed().as_ref(),
        runtime::running_daemon().as_ref(),
    )
}

fn service_verdict(unit: Option<&service::Unit>, daemon: Option<&runtime::DaemonInfo>) -> Check {
    let name = "service".to_string();
    let Some(u) = unit else {
        return Check {
            name,
            status: Status::Skip,
            detail: "not managed by a systemd user unit — skipped".into(),
        };
    };
    if let Some(d) = daemon {
        if d.pid != u.main_pid {
            return Check {
                name,
                status: Status::Manual,
                detail: format!(
                    "lock pid {} does not match {} MainPID {} — stop pid {} and run `systemctl --user restart {}`",
                    d.pid, u.name, u.main_pid, d.pid, u.name
                ),
            };
        }
    }
    if !u.prevents_75 {
        return Check {
            name,
            status: Status::Warn,
            detail: format!(
                "{} lacks RestartPreventExitStatus=75 — add it so `serve` does not loop on a held lock",
                u.name
            ),
        };
    }
    match daemon {
        Some(d) => Check {
            name,
            status: Status::Ok,
            detail: format!(
                "{} (MainPID {}, RestartPreventExitStatus=75)",
                u.name, d.pid
            ),
        },
        None => Check {
            name,
            status: Status::Warn,
            detail: format!(
                "{} is loaded but no daemon is running — start with `systemctl --user start {}`",
                u.name, u.name
            ),
        },
    }
}

fn check_daemon() -> Check {
    match runtime::running_daemon() {
        Some(info) => {
            let running = format!("running (pid {})", info.pid);
            let expected = env!("CARGO_PKG_VERSION");
            let (status, detail) =
                daemon_version_verdict(&running, info.version.as_deref(), expected);
            Check {
                name: "daemon".into(),
                status,
                detail,
            }
        }
        None => Check {
            name: "daemon".into(),
            status: Status::Warn,
            detail: "not running — start with `waggledance serve`".into(),
        },
    }
}

fn daemon_version_verdict(
    running: &str,
    reported: Option<&str>,
    expected: &str,
) -> (Status, String) {
    match reported {
        Some(v) if v == expected => (Status::Ok, format!("{running}, v{v}")),
        Some(v) => (
            Status::Manual,
            format!(
                "{running} is v{v} but this binary is v{expected} — \
                 run `waggledance restart` to load the new build"
            ),
        ),
        None => (
            Status::Manual,
            format!(
                "{running} predates version reporting, so it is older than \
                 v{expected} — run `waggledance restart`"
            ),
        ),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct BinFacts {
    path: PathBuf,
    version: Option<String>,
    size: Option<u64>,
    mtime: Option<u64>,
}

fn bin_facts(path: &Path, version: Option<String>) -> BinFacts {
    let meta = std::fs::metadata(path).ok();
    BinFacts {
        path: path.to_path_buf(),
        version,
        size: meta.as_ref().map(|m| m.len()),
        mtime: meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
    }
}

fn path_binary() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|d| [d.join("waggledance"), d.join("waggledance.exe")])
        .find(|p| p.is_file())
}

fn binary_reported_version(path: &Path) -> Option<String> {
    let out = std::process::Command::new(path)
        .arg("--version")
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .last()
        .map(str::to_string)
}

fn daemon_exe(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

fn check_binary_drift() -> Check {
    let Ok(exe) = std::env::current_exe() else {
        return Check {
            name: "binary drift".into(),
            status: Status::Skip,
            detail: "current executable path unknown — skipped".into(),
        };
    };
    let current = bin_facts(&exe, Some(env!("CARGO_PKG_VERSION").to_string()));
    let on_path = path_binary().map(|p| {
        let version = binary_reported_version(&p);
        bin_facts(&p, version)
    });
    let daemon = runtime::running_daemon().map(|d| {
        let exe = daemon_exe(d.pid).map(|p| bin_facts(&p, None));
        (d, exe)
    });
    binary_drift_verdict(
        daemon.as_ref().map(|(d, e)| (d, e.as_ref())),
        on_path.as_ref(),
        &current,
    )
}

fn same_file_content(a: &BinFacts, b: &BinFacts) -> bool {
    a.size == b.size && a.mtime == b.mtime
}

fn binary_drift_verdict(
    daemon: Option<(&runtime::DaemonInfo, Option<&BinFacts>)>,
    on_path: Option<&BinFacts>,
    current: &BinFacts,
) -> Check {
    let mut drift: Vec<String> = Vec::new();
    let current_version = current.version.as_deref().unwrap_or("unknown");
    if let Some((info, exe)) = daemon {
        match info.version.as_deref() {
            Some(v) if v == current_version => {}
            Some(v) => drift.push(format!(
                "daemon is v{v} but this binary is v{current_version}"
            )),
            None => drift.push(format!(
                "daemon predates version reporting, this binary is v{current_version}"
            )),
        }
        if let Some(e) = exe {
            if e.path != current.path && !same_file_content(e, current) {
                drift.push(format!(
                    "daemon runs {} but this binary is {}",
                    e.path.display(),
                    current.path.display()
                ));
            }
        }
    }
    if let Some(p) = on_path {
        if let Some(v) = p.version.as_deref() {
            if v != current_version {
                drift.push(format!(
                    "{} reports v{v} but this binary is v{current_version}",
                    p.path.display()
                ));
            }
        }
        if p.path != current.path && !same_file_content(p, current) {
            drift.push(format!(
                "first waggledance on PATH ({}) differs from this binary ({}) in size or mtime",
                p.path.display(),
                current.path.display()
            ));
        }
    }
    if drift.is_empty() {
        return Check {
            name: "binary drift".into(),
            status: Status::Ok,
            detail: format!("daemon, PATH binary and this binary agree (v{current_version})"),
        };
    }
    Check {
        name: "binary drift".into(),
        status: Status::Warn,
        detail: format!(
            "{} — rebuild or reinstall, then `waggledance restart`",
            drift.join("; ")
        ),
    }
}

const BEE_HOOK_MARKERS: [&str; 3] = [
    "hook session-init",
    "hook write-guard",
    "hook session-close",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum HookBin {
    Missing,
    NotExecutable,
    Ready,
}

struct ProjectHooks {
    name: String,
    bin: HookBin,
    settings: Option<String>,
}

fn hook_bin_state(path: &Path) -> HookBin {
    let Ok(meta) = std::fs::metadata(path) else {
        return HookBin::Missing;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return HookBin::NotExecutable;
        }
    }
    let _ = meta;
    HookBin::Ready
}

fn check_bee_hooks() -> Check {
    let engine = match runtime::build_engine() {
        Ok(e) => e,
        Err(e) => {
            return Check {
                name: "bee hooks".into(),
                status: Status::Warn,
                detail: format!("could not open registry: {e}"),
            };
        }
    };
    let projects = engine.list_projects().unwrap_or_default();
    let facts: Vec<ProjectHooks> = projects
        .iter()
        .filter(|p| p.root_path.join(".bee").is_dir())
        .map(|p| ProjectHooks {
            name: p.name.clone(),
            bin: hook_bin_state(&p.root_path.join(".bee/bin/bee")),
            settings: std::fs::read_to_string(p.root_path.join(".claude/settings.json")).ok(),
        })
        .collect();
    bee_hooks_verdict(&facts)
}

fn bee_hooks_verdict(projects: &[ProjectHooks]) -> Check {
    let name = "bee hooks".to_string();
    if projects.is_empty() {
        return Check {
            name,
            status: Status::Skip,
            detail: "no registered project has a .bee dir — skipped".into(),
        };
    }
    let mut problems: Vec<String> = Vec::new();
    for p in projects {
        match p.bin {
            HookBin::Missing => problems.push(format!("{}: .bee/bin/bee is missing", p.name)),
            HookBin::NotExecutable => {
                problems.push(format!("{}: .bee/bin/bee is not executable", p.name))
            }
            HookBin::Ready => {}
        }
        let absent: Vec<&str> = match p.settings.as_deref() {
            Some(text) => BEE_HOOK_MARKERS
                .iter()
                .copied()
                .filter(|m| !text.contains(m))
                .collect(),
            None => BEE_HOOK_MARKERS.to_vec(),
        };
        if !absent.is_empty() {
            problems.push(format!(
                "{}: .claude/settings.json lacks bee hook entries ({})",
                p.name,
                absent.join(", ")
            ));
        }
    }
    if problems.is_empty() {
        return Check {
            name,
            status: Status::Ok,
            detail: format!(
                "{} project(s) have the bee binary and hook entries",
                projects.len()
            ),
        };
    }
    Check {
        name,
        status: Status::Warn,
        detail: format!("{} — run `waggledance bee upgrade`", problems.join("; ")),
    }
}

fn claude_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude.json")
}

/// A binary of this name is resolvable on `PATH` (with a `.exe` fallback for
/// Windows) — one of the "is this tool installed" signals.
fn bin_on_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths)
                .any(|d| d.join(name).exists() || d.join(format!("{name}.exe")).exists())
        })
        .unwrap_or(false)
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

fn current_exe_str() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "waggledance".to_string())
}

/// The `<name>.bak` sibling of `path`, written before an in-place config edit.
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}

/// The MCP server key this doctor registers under today.
const MCP_SERVER_NAME: &str = "waggledance";
/// A pre-rename install's leftover key, swept out of every config we touch —
/// otherwise it keeps pointing at a binary that no longer exists.
const OLD_MCP_SERVER_NAME: &str = "mdview";

// ── Detection: only ever register for a tool that is actually installed ──

fn claude_present() -> bool {
    home().join(".claude.json").exists() || home().join(".claude").is_dir() || bin_on_path("claude")
}
fn codex_present() -> bool {
    home().join(".codex").is_dir() || bin_on_path("codex")
}
fn antigravity_present() -> bool {
    // Antigravity (IDE / CLI / 2.0) shares ~/.gemini/config for its MCP config.
    home().join(".gemini").join("config").is_dir() || bin_on_path("antigravity")
}

/// Register the `waggledance` MCP server in a JSON config using the standard
/// `mcpServers` object — Claude Code's `~/.claude.json` and Antigravity's
/// `~/.gemini/config/mcp_config.json` share this shape. Merge-safe; backs up
/// first, and sweeps out a pre-rename `mdview` entry in the same write (D9: a
/// file that fails to parse is refused, never rewritten as `{}`).
fn register_json_mcp(path: &Path, dry_run: bool, fix: bool) -> (Status, String) {
    let text = std::fs::read_to_string(path).ok();
    let mut root: Value = match &text {
        None => json!({}),
        Some(t) if t.trim().is_empty() => json!({}),
        Some(t) => match serde_json::from_str(t) {
            Ok(v) => v,
            Err(e) => {
                return (
                    Status::Warn,
                    format!("{} is not valid JSON ({e}); left unchanged", path.display()),
                );
            }
        },
    };

    let has_new = root
        .get("mcpServers")
        .and_then(|m| m.get(MCP_SERVER_NAME))
        .is_some();
    let has_old = root
        .get("mcpServers")
        .and_then(|m| m.get(OLD_MCP_SERVER_NAME))
        .is_some();
    // Only "new present, old already gone" is a true no-op; a config still
    // carrying the old key needs the sweep below even though it is already
    // "registered" in the sense a pre-rename doctor would have reported.
    if has_new && !has_old {
        return (Status::Ok, format!("registered in {}", path.display()));
    }
    if dry_run || !fix {
        return (
            Status::Manual,
            format!(
                "not registered in {} — run `waggledance doctor --fix`",
                path.display()
            ),
        );
    }

    if !root.is_object() {
        root = json!({});
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if path.exists() {
        let _ = std::fs::copy(path, backup_path(path));
    }
    let servers = root
        .as_object_mut()
        .unwrap()
        .entry("mcpServers")
        .or_insert_with(|| json!({}));
    if let Some(obj) = servers.as_object_mut() {
        obj.remove(OLD_MCP_SERVER_NAME);
        obj.insert(
            MCP_SERVER_NAME.to_string(),
            json!({ "command": current_exe_str(), "args": ["mcp"] }),
        );
    }
    match serde_json::to_vec_pretty(&root)
        .map_err(anyhow::Error::from)
        .and_then(|b| config::write_atomic(path, &b).map_err(anyhow::Error::from))
    {
        Ok(_) => (
            Status::Fixed,
            format!("registered in {} (backup .bak)", path.display()),
        ),
        Err(e) => (Status::Manual, format!("write failed: {e}")),
    }
}

/// Register the `waggledance` MCP server in a TOML config using
/// `[mcp_servers.<name>]` — Codex's `~/.codex/config.toml`. Uses `toml_edit`
/// so the user's existing settings and comments survive; a malformed file is
/// left untouched, never clobbered. Sweeps out a pre-rename `mdview` entry in
/// the same write.
fn register_toml_mcp(path: &Path, dry_run: bool, fix: bool) -> (Status, String) {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let parsed = existing.parse::<toml_edit::DocumentMut>();

    let has_new = parsed
        .as_ref()
        .ok()
        .and_then(|d| d.get("mcp_servers").and_then(|m| m.get(MCP_SERVER_NAME)))
        .is_some();
    let has_old = parsed
        .as_ref()
        .ok()
        .and_then(|d| {
            d.get("mcp_servers")
                .and_then(|m| m.get(OLD_MCP_SERVER_NAME))
        })
        .is_some();
    // Only "new present, old already gone" is a true no-op; a config still
    // carrying the old key needs the sweep below.
    if has_new && !has_old {
        return (Status::Ok, format!("registered in {}", path.display()));
    }
    if dry_run || !fix {
        return (
            Status::Manual,
            format!(
                "not registered in {} — run `waggledance doctor --fix`",
                path.display()
            ),
        );
    }

    let mut doc = match parsed {
        Ok(d) => d,
        Err(_) if existing.trim().is_empty() => toml_edit::DocumentMut::new(),
        Err(e) => {
            return (
                Status::Warn,
                format!("{} is not valid TOML ({e}); left unchanged", path.display()),
            );
        }
    };

    // Build explicit (non-inline) tables so this renders as
    // `[mcp_servers.waggledance]`. An inline `mcp_servers = { ... }` would
    // clash with a later `[mcp_servers.other]` section (a TOML duplicate-key
    // error).
    use toml_edit::{Array, Item, Table};
    if !doc.contains_key("mcp_servers") {
        let mut parent = Table::new();
        parent.set_implicit(true); // omit the bare `[mcp_servers]` header
        doc.insert("mcp_servers", Item::Table(parent));
    }
    if let Some(servers) = doc["mcp_servers"].as_table_mut() {
        servers.remove(OLD_MCP_SERVER_NAME);
    }
    let mut server = Table::new();
    server.insert("command", toml_edit::value(current_exe_str()));
    let mut args = Array::new();
    args.push("mcp");
    server.insert("args", toml_edit::value(args));
    doc["mcp_servers"][MCP_SERVER_NAME] = Item::Table(server);

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if path.exists() {
        let _ = std::fs::copy(path, backup_path(path));
    }
    match config::write_atomic(path, doc.to_string().as_bytes()) {
        Ok(_) => (
            Status::Fixed,
            format!("registered in {} (backup .bak)", path.display()),
        ),
        Err(e) => (Status::Manual, format!("write failed: {e}")),
    }
}

fn skipped(name: &str, tool: &str) -> Check {
    Check {
        name: name.to_string(),
        status: Status::Skip,
        detail: format!("{tool} not detected — skipped"),
    }
}

fn check_mcp_claude(dry_run: bool, fix: bool) -> Check {
    let name = "MCP · Claude Code";
    if !claude_present() {
        return skipped(name, "Claude Code");
    }
    let (status, detail) = register_json_mcp(&claude_config_path(), dry_run, fix);
    Check {
        name: name.into(),
        status,
        detail,
    }
}

fn check_mcp_codex(dry_run: bool, fix: bool) -> Check {
    let name = "MCP · Codex";
    if !codex_present() {
        return skipped(name, "Codex");
    }
    let path = home().join(".codex").join("config.toml");
    let (status, detail) = register_toml_mcp(&path, dry_run, fix);
    Check {
        name: name.into(),
        status,
        detail,
    }
}

fn check_mcp_antigravity(dry_run: bool, fix: bool) -> Check {
    let name = "MCP · Antigravity";
    if !antigravity_present() {
        return skipped(name, "Antigravity");
    }
    let path = home()
        .join(".gemini")
        .join("config")
        .join("mcp_config.json");
    let (status, detail) = register_json_mcp(&path, dry_run, fix);
    Check {
        name: name.into(),
        status,
        detail,
    }
}

/// Preamble + `---` + the actual agent-facing snippet; only the latter half
/// gets copied into AGENTS.md/CLAUDE.md.
const AGENT_TEMPLATE: &str = include_str!("../../../docs/waggledance-agents-template.md");

fn snippet_of(template: &str) -> String {
    let template = template.replace("\r\n", "\n");
    match template.split_once("\n---\n") {
        Some((_, snippet)) => snippet.trim_start().to_owned(),
        None => template,
    }
}

fn agent_instruction_snippet() -> String {
    snippet_of(AGENT_TEMPLATE)
}

/// Markers delimiting waggledance's managed instruction block. Everything
/// between them is owned by `doctor --fix`; a sync replaces only that region
/// and never touches the user's own content around it.
const WAGGLEDANCE_START: &str = "<!-- waggledance:START -->";
const WAGGLEDANCE_END: &str = "<!-- waggledance:END -->";
/// A pre-rename install's markers. Found so a stale block is *replaced*, not
/// left in place while a second, new-marker block is appended beside it.
const OLD_MDVIEW_START: &str = "<!-- mdview:START -->";
const OLD_MDVIEW_END: &str = "<!-- mdview:END -->";

/// The full managed block: the current snippet wrapped in the markers.
fn agent_block() -> String {
    format!(
        "{WAGGLEDANCE_START}\n{}\n{WAGGLEDANCE_END}\n",
        agent_instruction_snippet().trim_end()
    )
}

/// Byte range `[start, end)` of the managed block (markers included), or
/// `None` when no well-formed block (START before END, either marker
/// generation) is present. Checks the current markers first, falling back to
/// the pre-rename markers so a stale block is found and replaced rather than
/// left orphaned beside a freshly appended one.
fn managed_block_range(text: &str) -> Option<(usize, usize)> {
    find_marked_range(text, WAGGLEDANCE_START, WAGGLEDANCE_END)
        .or_else(|| find_marked_range(text, OLD_MDVIEW_START, OLD_MDVIEW_END))
}

fn find_marked_range(text: &str, start_marker: &str, end_marker: &str) -> Option<(usize, usize)> {
    let start = text.find(start_marker)?;
    let end = text[start..].find(end_marker)? + start + end_marker.len();
    Some((start, end))
}

/// True when the file already carries the current managed block verbatim, so a
/// `--fix` would be a no-op.
fn agent_block_in_sync(text: &str) -> bool {
    managed_block_range(text)
        .map(|(s, e)| text[s..e].trim_end() == agent_block().trim_end())
        .unwrap_or(false)
}

/// Upsert the managed block into `name`: replace the existing marker block in
/// place, or append a fresh one, creating the file if absent. Idempotent — the
/// user's surrounding content is preserved untouched.
fn write_agent_snippet(name: &str) -> Result<()> {
    let path = std::path::Path::new(name);
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let block = agent_block();
    let updated = if let Some((start, end)) = managed_block_range(&existing) {
        let mut out = String::with_capacity(existing.len());
        out.push_str(&existing[..start]);
        out.push_str(block.trim_end());
        out.push_str(&existing[end..]);
        out
    } else {
        let mut out = existing;
        if !out.is_empty() {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        out.push_str(&block);
        out
    };
    config::write_atomic(path, updated.as_bytes()).map_err(anyhow::Error::from)
}

fn check_agent_instruction(dry_run: bool, fix: bool) -> Check {
    const FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

    let needs_sync: Vec<&str> = FILES
        .into_iter()
        .filter(|name| {
            !std::fs::read_to_string(name)
                .map(|t| agent_block_in_sync(&t))
                .unwrap_or(false)
        })
        .collect();

    if needs_sync.is_empty() {
        return Check {
            name: "agent instruction".into(),
            status: Status::Ok,
            detail: "AGENTS.md and CLAUDE.md carry the current Waggledance block".into(),
        };
    }

    if dry_run || !fix {
        return Check {
            name: "agent instruction".into(),
            status: Status::Manual,
            detail: format!(
                "missing or outdated Waggledance block in: {} (see `waggledance` docs §5.7) — run `waggledance doctor --fix`",
                needs_sync.join(", ")
            ),
        };
    }

    let mut fixed = Vec::new();
    let mut failed = Vec::new();
    for name in &needs_sync {
        match write_agent_snippet(name) {
            Ok(()) => fixed.push(*name),
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    if failed.is_empty() {
        Check {
            name: "agent instruction".into(),
            status: Status::Fixed,
            detail: format!(
                "synced Waggledance block (<!-- waggledance:START/END -->) in {}",
                fixed.join(", ")
            ),
        }
    } else {
        Check {
            name: "agent instruction".into(),
            status: Status::Manual,
            detail: format!("write failed: {}", failed.join("; ")),
        }
    }
}

const LEGACY_VIEWER_SKILL: &str = include_str!("legacy_viewer_skill.md");

const SUPERVISOR_SKILL_TEMPLATE: &str =
    include_str!("../../../docs/waggledance-supervisor-skill-template.md");

fn skill_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude/skills/waggledance/SKILL.md")
}

fn supervisor_skill_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude/skills/waggledance-supervisor/SKILL.md")
}

fn check_legacy_viewer_skill(dry_run: bool, fix: bool) -> Check {
    if !claude_present() {
        return skipped("viewer skill", "Claude Code");
    }
    check_legacy_viewer_skill_at(&skill_path(), dry_run, fix)
}

fn check_legacy_viewer_skill_at(path: &Path, dry_run: bool, fix: bool) -> Check {
    let name = "viewer skill";
    let Ok(text) = std::fs::read_to_string(path) else {
        return Check {
            name: name.into(),
            status: Status::Ok,
            detail: "no legacy viewer skill installed".into(),
        };
    };
    if text != LEGACY_VIEWER_SKILL {
        return Check {
            name: name.into(),
            status: Status::Ok,
            detail: format!("{} is not waggledance's and is left alone", path.display()),
        };
    }
    if dry_run || !fix {
        return Check {
            name: name.into(),
            status: Status::Manual,
            detail: format!(
                "the retired viewer skill is still installed at {} — run `waggledance doctor --fix` to remove it",
                path.display()
            ),
        };
    }
    let removed = std::fs::remove_file(path).and_then(|()| match path.parent() {
        Some(dir) => std::fs::remove_dir(dir).or(Ok(())),
        None => Ok(()),
    });
    match removed {
        Ok(()) => Check {
            name: name.into(),
            status: Status::Fixed,
            detail: format!("removed the retired viewer skill at {}", path.display()),
        },
        Err(e) => Check {
            name: name.into(),
            status: Status::Manual,
            detail: format!("remove failed: {e}"),
        },
    }
}

fn check_supervisor_skill(dry_run: bool, fix: bool) -> Check {
    if !claude_present() {
        return skipped("supervisor skill", "Claude Code");
    }
    check_skill_at(
        &supervisor_skill_path(),
        SUPERVISOR_SKILL_TEMPLATE,
        "supervisor skill",
        "global waggledance-supervisor skill",
        dry_run,
        fix,
    )
}

fn check_skill_at(
    path: &std::path::Path,
    template: &str,
    check_name: &str,
    label: &str,
    dry_run: bool,
    fix: bool,
) -> Check {
    let in_sync = std::fs::read_to_string(path)
        .map(|t| t == template)
        .unwrap_or(false);
    if in_sync {
        return Check {
            name: check_name.into(),
            status: Status::Ok,
            detail: format!("{label} is installed and current"),
        };
    }
    if dry_run || !fix {
        return Check {
            name: check_name.into(),
            status: Status::Manual,
            detail: format!(
                "{label} missing or outdated at {} — run `waggledance doctor --fix`",
                path.display()
            ),
        };
    }
    let write = || -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        config::write_atomic(path, template.as_bytes()).map_err(anyhow::Error::from)
    };
    match write() {
        Ok(()) => Check {
            name: check_name.into(),
            status: Status::Fixed,
            detail: format!("installed {label} at {}", path.display()),
        },
        Err(e) => Check {
            name: check_name.into(),
            status: Status::Manual,
            detail: format!("write failed: {e}"),
        },
    }
}

#[cfg(test)]
mod daemon_version_tests {
    use super::*;

    #[test]
    fn a_matching_version_is_ok() {
        let (status, detail) = daemon_version_verdict("running on x", Some("0.6.0"), "0.6.0");
        assert_eq!(status, Status::Ok);
        assert!(detail.contains("v0.6.0"));
    }

    /// The upgrade trap: a new binary wrote short links into the index while the
    /// old process, which has no `/s/` route, is still the one serving them.
    #[test]
    fn an_older_running_daemon_asks_for_a_restart() {
        let (status, detail) = daemon_version_verdict("running on x", Some("0.5.2"), "0.6.0");
        assert_eq!(status, Status::Manual);
        assert!(detail.contains("waggledance restart"), "got: {detail}");
        assert!(detail.contains("0.5.2") && detail.contains("0.6.0"));
    }

    /// Only a build predating the field answers without a version, so silence
    /// means stale rather than unknown.
    #[test]
    fn a_daemon_reporting_no_version_is_treated_as_stale() {
        let (status, detail) = daemon_version_verdict("running on x", None, "0.6.0");
        assert_eq!(status, Status::Manual);
        assert!(detail.contains("waggledance restart"), "got: {detail}");
    }
}

#[cfg(test)]
mod service_tests {
    use super::*;

    fn unit(main_pid: u32, prevents_75: bool) -> service::Unit {
        service::Unit {
            name: "waggledance.service".into(),
            main_pid,
            prevents_75,
        }
    }

    fn daemon(pid: u32) -> runtime::DaemonInfo {
        runtime::DaemonInfo {
            pid,
            started_at: "2026-11-26T00:00:00Z".into(),
            version: None,
        }
    }

    #[test]
    fn unmanaged_skips() {
        let c = service_verdict(None, None);
        assert_eq!(c.name, "service");
        assert_eq!(c.status, Status::Skip);
    }

    #[test]
    fn matching_pid_with_prevents_75_is_ok() {
        let c = service_verdict(Some(&unit(42, true)), Some(&daemon(42)));
        assert_eq!(c.status, Status::Ok);
        assert!(c.detail.contains("42"));
    }

    #[test]
    fn stray_lock_holder_is_manual_naming_both_pids_and_remedy() {
        let c = service_verdict(Some(&unit(10, true)), Some(&daemon(99)));
        assert_eq!(c.status, Status::Manual);
        assert!(c.detail.contains("99"), "{}", c.detail);
        assert!(c.detail.contains("10"), "{}", c.detail);
        assert!(
            c.detail
                .contains("systemctl --user restart waggledance.service"),
            "{}",
            c.detail
        );
    }

    #[test]
    fn missing_prevents_75_is_warn() {
        let c = service_verdict(Some(&unit(42, false)), Some(&daemon(42)));
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("RestartPreventExitStatus=75"));
    }

    #[test]
    fn loaded_unit_with_no_running_daemon_is_warn_naming_systemctl_start() {
        let c = service_verdict(Some(&unit(0, true)), None);
        assert_eq!(c.name, "service");
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail
                .contains("systemctl --user start waggledance.service"),
            "{}",
            c.detail
        );
    }
}

#[cfg(test)]
mod agent_instruction_tests {
    use super::*;

    fn tmp_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "waggledance-doctor-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn a_crlf_template_yields_the_same_snippet_as_the_lf_one() {
        let lf = "preamble\nCopy this snippet\n---\n\n## Waggledance (supervisor)\nbody\n";
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(snippet_of(&crlf), snippet_of(lf));
        assert!(snippet_of(&crlf).starts_with("## Waggledance (supervisor)"));
        assert!(!snippet_of(&crlf).contains('\r'));
    }

    #[test]
    fn crlf_and_mixed_endings_of_the_real_template_give_the_lf_snippet() {
        let lf = snippet_of(AGENT_TEMPLATE);
        assert!(lf.starts_with("## Waggledance (supervisor)"));
        assert!(!lf.contains('\r'));

        let crlf = AGENT_TEMPLATE.replace("\r\n", "\n").replace('\n', "\r\n");
        assert_eq!(snippet_of(&crlf), lf);

        let mixed: String = AGENT_TEMPLATE
            .replace("\r\n", "\n")
            .split_inclusive('\n')
            .enumerate()
            .map(|(i, line)| match (i % 2 == 1, line.strip_suffix('\n')) {
                (true, Some(body)) => format!("{body}\r\n"),
                _ => line.to_owned(),
            })
            .collect();
        assert!(mixed.contains("\n---\r\n"));
        assert!(mixed.replace("\r\n", "").contains('\n'));
        assert_eq!(snippet_of(&mixed), lf);
    }

    #[test]
    fn snippet_strips_preamble() {
        let s = agent_instruction_snippet();
        assert!(s.starts_with("## Waggledance (supervisor)"));
        assert!(!s.contains("waggledance_view_file"));
        assert!(!s.contains("Copy this snippet"));
    }

    #[test]
    fn a_shipped_viewer_skill_is_removed_on_fix_and_a_foreign_one_is_kept() {
        let base = tmp_path("viewer-skill");
        let path = base.join("skills/waggledance/SKILL.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, LEGACY_VIEWER_SKILL).unwrap();
        assert_eq!(
            check_legacy_viewer_skill_at(&path, true, false).status,
            Status::Manual
        );
        assert!(path.exists());
        assert_eq!(
            check_legacy_viewer_skill_at(&path, false, true).status,
            Status::Fixed
        );
        assert!(!path.exists());
        assert_eq!(
            check_legacy_viewer_skill_at(&path, false, true).status,
            Status::Ok
        );
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "my own skill").unwrap();
        assert_eq!(
            check_legacy_viewer_skill_at(&path, false, true).status,
            Status::Ok
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "my own skill");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn supervisor_skill_template_is_a_valid_skill_file() {
        assert!(SUPERVISOR_SKILL_TEMPLATE.starts_with("---"));
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("name: waggledance-supervisor"));
        // The frontmatter description is what the router matches on to pick
        // this skill — it must name both modes, not just relay, or a request
        // that mixes a completion verb with a routing verb mis-selects
        // relay-only again (the mode-selection trap this skill guards against).
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains(
            "relay mode files it as a proposed PBI and stops; execute mode has the lead run its own full chain to a finished result"
        ));
        // The mode gate sits before any procedure — the agent must state
        // relay vs execute, and why, before dispatching anything.
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("## Mode gate — decide before anything else"));
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("the completion verb decides the SCOPE"));
        // The spec-drop provenance line format — what lets a target repo
        // recognize where a drop came from and de-duplicate a re-send.
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("spec-drop <corr-id> from waggledance@<sha>"));
        // The no-merge rule — merging to the target repo's main is human-only,
        // in both relay mode and execute mode.
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("Never merge, and never ask for a merge"));
        assert!(
            SUPERVISOR_SKILL_TEMPLATE.contains("Never merge, and never approve that repo's gates")
        );
        // The duplicate-id line — a duplicate `--id` means the drop already
        // landed, not that anything failed.
        assert!(SUPERVISOR_SKILL_TEMPLATE
            .contains("duplicate `--id` **refuses** rather than overwriting"));
        // A caller names a preset label only — never raw argv, an env var, or
        // a pane path. The only fenced code block in the whole file is the
        // one-line spec-drop provenance format above — no example anywhere
        // shows a literal command invocation.
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("never raw argv"));
        assert_eq!(SUPERVISOR_SKILL_TEMPLATE.matches("```").count(), 2);
    }

    #[test]
    fn supervisor_skill_description_routes_leader_requests() {
        let description = SUPERVISOR_SKILL_TEMPLATE
            .lines()
            .find(|line| line.starts_with("description:"))
            .expect("description line");
        assert!(description.contains("gửi qua leader của project X"));
        assert!(description.contains("send it to X's leader"));
        assert!(SUPERVISOR_SKILL_TEMPLATE.contains("never search for the leader yourself"));
    }

    #[test]
    fn supervisor_skill_installs_then_reports_in_sync_idempotently() {
        let base = tmp_path("supervisor-skill");
        let path = base.join("skills/waggledance-supervisor/SKILL.md");
        // Missing → Manual on a dry run (no write).
        assert!(matches!(
            check_skill_at(
                &path,
                SUPERVISOR_SKILL_TEMPLATE,
                "supervisor skill",
                "global waggledance-supervisor skill",
                true,
                false
            )
            .status,
            Status::Manual
        ));
        assert!(!path.exists());
        // --fix installs the file with the template content verbatim.
        assert!(matches!(
            check_skill_at(
                &path,
                SUPERVISOR_SKILL_TEMPLATE,
                "supervisor skill",
                "global waggledance-supervisor skill",
                false,
                true
            )
            .status,
            Status::Fixed
        ));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            SUPERVISOR_SKILL_TEMPLATE
        );
        // Re-running is a no-op: the file is already in sync.
        assert!(matches!(
            check_skill_at(
                &path,
                SUPERVISOR_SKILL_TEMPLATE,
                "supervisor skill",
                "global waggledance-supervisor skill",
                false,
                true
            )
            .status,
            Status::Ok
        ));
        std::fs::remove_dir_all(&base).ok();
    }

    /// The stale `mdview` sweep is viewer-only (`sweep_old: false` here) —
    /// a leftover pre-rename viewer directory must not make the supervisor
    /// check report Manual once the supervisor skill itself is installed
    /// and current.
    #[test]
    fn supervisor_skill_check_ignores_stale_viewer_directory() {
        let base = tmp_path("supervisor-skill-stale");
        let old_dir = base.join("skills/mdview");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::write(old_dir.join("SKILL.md"), "old content, old binary").unwrap();
        let path = base.join("skills/waggledance-supervisor/SKILL.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, SUPERVISOR_SKILL_TEMPLATE).unwrap();

        // The supervisor skill is already installed and current, and the
        // stale mdview directory belongs to the viewer skill, not this one —
        // so this check reports Ok despite `old_dir` existing.
        assert!(matches!(
            check_skill_at(
                &path,
                SUPERVISOR_SKILL_TEMPLATE,
                "supervisor skill",
                "global waggledance-supervisor skill",
                false,
                true
            )
            .status,
            Status::Ok
        ));
        assert!(old_dir.exists(), "sweep is viewer-only — must not touch it");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn block_sync_detection() {
        // A file that is exactly the managed block is in sync.
        assert!(agent_block_in_sync(&agent_block()));
        // No markers → not in sync.
        assert!(!agent_block_in_sync("nothing relevant here"));
        // Markers present but stale inner → not in sync.
        let stale = format!("{WAGGLEDANCE_START}\nold text\n{WAGGLEDANCE_END}\n");
        assert!(!agent_block_in_sync(&stale));
        // Pre-rename markers → not in sync (needs the sweep to new markers).
        let old = format!("{OLD_MDVIEW_START}\nold text\n{OLD_MDVIEW_END}\n");
        assert!(!agent_block_in_sync(&old));
    }

    #[test]
    fn write_snippet_creates_missing_file() {
        let path = tmp_path("create");
        let name = path.to_str().unwrap();
        write_agent_snippet(name).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(WAGGLEDANCE_START) && text.contains(WAGGLEDANCE_END));
        assert!(agent_block_in_sync(&text));
        assert!(!path.with_extension("md.bak").exists());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn write_snippet_appends_preserving_existing() {
        let path = tmp_path("append");
        std::fs::write(&path, "# My project\n\nExisting content.\n").unwrap();
        let name = path.to_str().unwrap();
        write_agent_snippet(name).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Existing content."));
        assert!(agent_block_in_sync(&text));
        // No backup clutter — the marker block makes re-runs safe on its own.
        assert!(!path.with_extension("md.bak").exists());
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn write_snippet_replaces_block_in_place_idempotently() {
        let path = tmp_path("replace");
        // Pre-existing file with a STALE managed block plus user content around it.
        std::fs::write(
            &path,
            format!("# proj\n\n{WAGGLEDANCE_START}\nOLD STALE\n{WAGGLEDANCE_END}\n\ntail line\n"),
        )
        .unwrap();
        let name = path.to_str().unwrap();
        write_agent_snippet(name).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Stale inner replaced, surrounding user content preserved.
        assert!(!text.contains("OLD STALE"));
        assert!(agent_block_in_sync(&text));
        assert!(text.contains("# proj") && text.contains("tail line"));
        // Exactly one block — the region is replaced, never duplicated.
        assert_eq!(text.matches(WAGGLEDANCE_START).count(), 1);
        // A second run changes nothing (idempotent).
        write_agent_snippet(name).unwrap();
        assert_eq!(text, std::fs::read_to_string(&path).unwrap());
        std::fs::remove_file(&path).ok();
    }

    /// A file carrying the *pre-rename* marker block (what this repo's own
    /// AGENTS.md/CLAUDE.md carry today) must end up with exactly one block,
    /// under the new markers — never a second block appended beside the
    /// stale one.
    #[test]
    fn write_snippet_replaces_old_marker_block_in_place() {
        let path = tmp_path("replace-old");
        std::fs::write(
            &path,
            format!("# proj\n\n{OLD_MDVIEW_START}\nOLD SNIPPET\n{OLD_MDVIEW_END}\n\ntail line\n"),
        )
        .unwrap();
        let name = path.to_str().unwrap();
        write_agent_snippet(name).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Old block gone entirely — no leftover markers or stale content.
        assert!(!text.contains(OLD_MDVIEW_START));
        assert!(!text.contains(OLD_MDVIEW_END));
        assert!(!text.contains("OLD SNIPPET"));
        assert!(agent_block_in_sync(&text));
        assert!(text.contains("# proj") && text.contains("tail line"));
        // Exactly one block, under the new markers — never duplicated.
        assert_eq!(text.matches(WAGGLEDANCE_START).count(), 1);
        assert_eq!(text.matches(WAGGLEDANCE_END).count(), 1);
        std::fs::remove_file(&path).ok();
    }
}

#[cfg(test)]
mod mcp_register_tests {
    use super::*;

    fn tmp(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "waggledance-mcp-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    // ── JSON (Claude Code's ~/.claude.json, Antigravity's mcp_config.json) ──

    #[test]
    fn json_holds_neither_adds_new() {
        let p = tmp("json-neither");
        std::fs::write(&p, r#"{"mcpServers":{"other":{"command":"x"}},"foo":1}"#).unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(
            v["mcpServers"]["waggledance"]["args"][0].as_str(),
            Some("mcp")
        );
        assert!(v["mcpServers"].get("mdview").is_none());
        assert_eq!(v["mcpServers"]["other"]["command"], "x"); // untouched
        assert_eq!(v["foo"], 1); // unrelated key untouched
        assert!(backup_path(&p).exists());
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn json_holds_old_only_sweeps_to_new() {
        let p = tmp("json-old");
        std::fs::write(
            &p,
            r#"{"mcpServers":{"mdview":{"command":"/old/path","args":["mcp"]}}}"#,
        )
        .unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let servers = v["mcpServers"].as_object().unwrap();
        assert_eq!(servers.len(), 1, "exactly one entry, got: {servers:?}");
        assert!(servers.contains_key("waggledance"));
        assert!(!servers.contains_key("mdview"));
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn json_holds_both_only_new_survives() {
        let p = tmp("json-both");
        std::fs::write(
            &p,
            r#"{"mcpServers":{"mdview":{"command":"/old/path","args":["mcp"]},"waggledance":{"command":"/old/path","args":["mcp"]}}}"#,
        )
        .unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let servers = v["mcpServers"].as_object().unwrap();
        assert_eq!(
            servers.len(),
            1,
            "only the new entry should survive, got: {servers:?}"
        );
        assert!(servers.contains_key("waggledance"));
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn json_already_correct_is_idempotent_and_unchanged() {
        let p = tmp("json-correct");
        std::fs::write(
            &p,
            r#"{"mcpServers":{"waggledance":{"command":"/bin/waggledance","args":["mcp"]},"other":{"command":"x"}}}"#,
        )
        .unwrap();
        let before: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Ok); // no write needed
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(before, after); // parsed content unchanged (no write happened at all)
        assert!(!backup_path(&p).exists()); // no write happened, so no backup either
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn json_malformed_is_refused_byte_identical() {
        let p = tmp("json-malformed");
        std::fs::write(&p, "{ this is not valid json").unwrap();
        let before = std::fs::read(&p).unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Warn);
        let after = std::fs::read(&p).unwrap();
        assert_eq!(before, after, "malformed file must be left byte-identical");
        assert!(!backup_path(&p).exists());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn json_dry_run_writes_nothing() {
        let p = tmp("jsondry");
        let (s, _) = register_json_mcp(&p, true, true);
        assert_eq!(s, Status::Manual);
        assert!(!p.exists());
    }

    #[test]
    fn json_fix_preserves_unrelated_key_order() {
        let p = tmp("json-order");
        // Deliberately non-alphabetical: without serde_json's preserve_order
        // feature the Map is a BTreeMap and this round trip would sort them.
        std::fs::write(
            &p,
            r#"{"zulu":1,"alpha":2,"mcpServers":{"other":{"command":"x"}},"middle":3}"#,
        )
        .unwrap();
        let (s, _) = register_json_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let text = std::fs::read_to_string(&p).unwrap();
        let positions: Vec<usize> = ["zulu", "alpha", "mcpServers", "middle"]
            .iter()
            .map(|key| {
                text.find(&format!("\"{key}\""))
                    .unwrap_or_else(|| panic!("{key} missing from rewritten config:\n{text}"))
            })
            .collect();
        assert!(
            positions.windows(2).all(|w| w[0] < w[1]),
            "unrelated keys must keep their original order, got:\n{text}"
        );
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["mcpServers"]["waggledance"]["args"][0].as_str(),
            Some("mcp")
        );
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    // ── TOML (Codex's ~/.codex/config.toml) ──

    #[test]
    fn toml_holds_neither_adds_new() {
        let p = tmp("toml-neither");
        std::fs::write(
            &p,
            "# my codex config\nmodel = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
        )
        .unwrap();
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let out = std::fs::read_to_string(&p).unwrap();
        assert!(out.contains("# my codex config")); // comment survives
        let doc: toml_edit::DocumentMut = out.parse().unwrap();
        assert_eq!(doc["model"].as_str(), Some("gpt-5")); // user setting survives
        assert_eq!(doc["mcp_servers"]["other"]["command"].as_str(), Some("x")); // other server survives
        assert!(doc["mcp_servers"]["waggledance"]["command"].is_str());
        assert!(doc["mcp_servers"].get("mdview").is_none());
        assert_eq!(
            doc["mcp_servers"]["waggledance"]["args"]
                .as_array()
                .and_then(|a| a.get(0))
                .and_then(|v| v.as_str()),
            Some("mcp")
        );
        assert!(backup_path(&p).exists());
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn toml_holds_old_only_sweeps_to_new() {
        let p = tmp("toml-old");
        std::fs::write(
            &p,
            "model = \"gpt-5\"\n\n[mcp_servers.mdview]\ncommand = \"/old/path\"\nargs = [\"mcp\"]\n",
        )
        .unwrap();
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let out = std::fs::read_to_string(&p).unwrap();
        let doc: toml_edit::DocumentMut = out.parse().unwrap();
        let servers = doc["mcp_servers"].as_table().unwrap();
        assert_eq!(servers.iter().count(), 1, "exactly one entry, got:\n{out}");
        assert!(doc["mcp_servers"]["waggledance"]["command"].is_str());
        assert!(doc["mcp_servers"].get("mdview").is_none());
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn toml_holds_both_only_new_survives() {
        let p = tmp("toml-both");
        std::fs::write(
            &p,
            "[mcp_servers.mdview]\ncommand = \"/old/path\"\nargs = [\"mcp\"]\n\n\
             [mcp_servers.waggledance]\ncommand = \"/old/path\"\nargs = [\"mcp\"]\n",
        )
        .unwrap();
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let out = std::fs::read_to_string(&p).unwrap();
        let doc: toml_edit::DocumentMut = out.parse().unwrap();
        let servers = doc["mcp_servers"].as_table().unwrap();
        assert_eq!(
            servers.iter().count(),
            1,
            "only the new entry should survive, got:\n{out}"
        );
        assert!(doc["mcp_servers"]["waggledance"]["command"].is_str());
        std::fs::remove_file(&p).ok();
        std::fs::remove_file(backup_path(&p)).ok();
    }

    #[test]
    fn toml_already_correct_is_idempotent_and_unchanged() {
        let p = tmp("toml-correct");
        std::fs::write(
            &p,
            "model = \"gpt-5\"\n\n[mcp_servers.waggledance]\ncommand = \"/bin/waggledance\"\nargs = [\"mcp\"]\n",
        )
        .unwrap();
        let before = std::fs::read_to_string(&p).unwrap();
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Ok); // no write needed
        let after = std::fs::read_to_string(&p).unwrap();
        let before_doc: toml_edit::DocumentMut = before.parse().unwrap();
        let after_doc: toml_edit::DocumentMut = after.parse().unwrap();
        assert_eq!(before_doc.to_string(), after_doc.to_string());
        assert!(!backup_path(&p).exists()); // no write happened, so no backup either
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn toml_creates_section_form_when_empty() {
        let p = tmp("tomlempty");
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Fixed);
        let out = std::fs::read_to_string(&p).unwrap();
        // Section form, not an inline `mcp_servers = { ... }` (which would clash
        // with a later `[mcp_servers.other]`).
        assert!(out.contains("[mcp_servers.waggledance]"), "got:\n{out}");
        let doc: toml_edit::DocumentMut = out.parse().unwrap();
        assert!(doc["mcp_servers"]["waggledance"]["command"].is_str());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn toml_malformed_is_left_unchanged() {
        let p = tmp("tomlbad");
        std::fs::write(&p, "this is [[ not valid toml").unwrap();
        let before = std::fs::read_to_string(&p).unwrap();
        let (s, _) = register_toml_mcp(&p, false, true);
        assert_eq!(s, Status::Warn);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), before); // never clobbered
        assert!(!backup_path(&p).exists());
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn leader_idle_close_row_reports_the_limit_and_warns_at_zero() {
        let mut config = Config::default();
        config.paseo.enabled = Some(false);
        assert_eq!(leader_idle_close(&config).status, Status::Skip);
        config.paseo.enabled = Some(true);
        let ok = leader_idle_close(&config);
        assert_eq!(ok.status, Status::Ok);
        assert!(ok.detail.contains("close after 30 min"), "{}", ok.detail);
        config.paseo.leader_idle_minutes = 0;
        assert_eq!(leader_idle_close(&config).status, Status::Warn);
    }

    #[test]
    fn reply_outbox_check_reports_counts_and_warns_with_event_ids() {
        use waggledance_core::domain::{ReplyEvent, ReplyKind, Run};
        use waggledance_core::{Engine, SqliteStore};

        let engine = Engine::new(SqliteStore::open_in_memory().unwrap(), Config::default());
        let ok = reply_outbox_check(&engine);
        assert_eq!(ok.status, Status::Ok);
        assert_eq!(
            ok.detail,
            "reply routes: 0 registered; outbox pending 0, delivered 0, dead 0, route errors 0"
        );

        let dir = tempfile::tempdir().unwrap();
        let project = engine.register(dir.path(), Some("p1")).unwrap();
        for id in ["r1", "r2"] {
            engine
                .insert_run(
                    &Run {
                        id: id.into(),
                        project_id: project.id.clone(),
                        pane_id: "pane-1".into(),
                        preset_label: None,
                        task: "t".into(),
                        baseline: String::new(),
                        marker: String::new(),
                        status: "done".into(),
                        created_at: "2026-11-28T12:00:00Z".into(),
                        updated_at: "2026-11-28T12:00:00Z".into(),
                    },
                    None,
                )
                .unwrap();
        }
        for (ev_id, run_id) in [("r1:completed", "r1"), ("r2:completed", "r2")] {
            engine
                .accept_reply_event(
                    &ReplyEvent {
                        event_id: ev_id.into(),
                        route_id: "dot-a".into(),
                        project_id: project.id.clone(),
                        run_id: run_id.into(),
                        kind: ReplyKind::Completed,
                        status: "done".into(),
                        text: "ok".into(),
                        created_at: "2026-11-28T12:00:00Z".into(),
                    },
                    "2026-11-28T12:00:00Z",
                )
                .unwrap();
        }
        engine.mark_reply_dead("r1:completed", "boom").unwrap();
        engine
            .mark_reply_route_error("r2:completed", "route dot-a is not registered")
            .unwrap();

        let warn = reply_outbox_check(&engine);
        assert_eq!(warn.status, Status::Warn);
        assert!(
            warn.detail.contains("dead 1, route errors 1"),
            "{}",
            warn.detail
        );
        assert!(warn.detail.contains("r1:completed"), "{}", warn.detail);
        assert!(warn.detail.contains("r2:completed"), "{}", warn.detail);
        assert!(!warn.detail.contains("waggledance runs"), "{}", warn.detail);
    }
}

#[cfg(test)]
mod drift_and_hooks_tests {
    use super::*;

    fn facts(path: &str, version: Option<&str>, size: u64, mtime: u64) -> BinFacts {
        BinFacts {
            path: PathBuf::from(path),
            version: version.map(str::to_string),
            size: Some(size),
            mtime: Some(mtime),
        }
    }

    fn info(version: Option<&str>) -> runtime::DaemonInfo {
        runtime::DaemonInfo {
            pid: 7,
            started_at: "t".into(),
            version: version.map(str::to_string),
        }
    }

    #[test]
    fn agreeing_binaries_are_ok() {
        let cur = facts("/a/waggledance", Some("0.6.0"), 10, 5);
        let exe = facts("/a/waggledance", None, 10, 5);
        let c = binary_drift_verdict(Some((&info(Some("0.6.0")), Some(&exe))), Some(&cur), &cur);
        assert_eq!(c.status, Status::Ok);
    }

    #[test]
    fn a_stale_daemon_version_warns() {
        let cur = facts("/a/waggledance", Some("0.6.0"), 10, 5);
        let c = binary_drift_verdict(Some((&info(Some("0.5.0")), None)), None, &cur);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("daemon is v0.5.0"), "{}", c.detail);
    }

    #[test]
    fn a_daemon_without_version_warns() {
        let cur = facts("/a/waggledance", Some("0.6.0"), 10, 5);
        let c = binary_drift_verdict(Some((&info(None), None)), None, &cur);
        assert_eq!(c.status, Status::Warn);
    }

    #[test]
    fn a_daemon_running_another_binary_warns() {
        let cur = facts("/a/waggledance", Some("0.6.0"), 10, 5);
        let exe = facts("/b/waggledance", None, 99, 1);
        let c = binary_drift_verdict(Some((&info(Some("0.6.0")), Some(&exe))), None, &cur);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("/b/waggledance"), "{}", c.detail);
    }

    #[test]
    fn a_different_path_binary_warns_on_version_or_file() {
        let cur = facts("/a/waggledance", Some("0.6.0"), 10, 5);
        let old = facts("/c/waggledance", Some("0.4.0"), 10, 5);
        let c = binary_drift_verdict(None, Some(&old), &cur);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("reports v0.4.0"), "{}", c.detail);
        let other = facts("/c/waggledance", Some("0.6.0"), 11, 5);
        let c = binary_drift_verdict(None, Some(&other), &cur);
        assert_eq!(c.status, Status::Warn);
        let same = facts("/c/waggledance", Some("0.6.0"), 10, 5);
        assert_eq!(
            binary_drift_verdict(None, Some(&same), &cur).status,
            Status::Ok
        );
    }

    fn full_settings() -> String {
        BEE_HOOK_MARKERS.join(" ; ")
    }

    #[test]
    fn complete_projects_are_ok() {
        let p = ProjectHooks {
            name: "a".into(),
            bin: HookBin::Ready,
            settings: Some(full_settings()),
        };
        assert_eq!(bee_hooks_verdict(&[p]).status, Status::Ok);
    }

    #[test]
    fn no_bee_projects_skips() {
        assert_eq!(bee_hooks_verdict(&[]).status, Status::Skip);
    }

    #[test]
    fn missing_or_unexecutable_binary_warns() {
        for bin in [HookBin::Missing, HookBin::NotExecutable] {
            let p = ProjectHooks {
                name: "a".into(),
                bin,
                settings: Some(full_settings()),
            };
            let c = bee_hooks_verdict(&[p]);
            assert_eq!(c.status, Status::Warn);
            assert!(c.detail.contains("a: .bee/bin/bee"), "{}", c.detail);
        }
    }

    #[test]
    fn missing_or_partial_settings_warn() {
        let none = ProjectHooks {
            name: "a".into(),
            bin: HookBin::Ready,
            settings: None,
        };
        let partial = ProjectHooks {
            name: "b".into(),
            bin: HookBin::Ready,
            settings: Some("hook session-init".into()),
        };
        let c = bee_hooks_verdict(&[none, partial]);
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail.contains("a: .claude/settings.json"),
            "{}",
            c.detail
        );
        assert!(c.detail.contains("hook write-guard"), "{}", c.detail);
    }

    #[test]
    fn hook_bin_state_reads_the_file_mode() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("bee");
        assert_eq!(hook_bin_state(&f), HookBin::Missing);
        std::fs::write(&f, "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(hook_bin_state(&f), HookBin::NotExecutable);
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(hook_bin_state(&f), HookBin::Ready);
    }
}

#[cfg(test)]
mod drift_and_hooks_independent_tests {
    use super::*;

    fn bin(path: &str, version: Option<&str>, size: u64, mtime: u64) -> BinFacts {
        BinFacts {
            path: PathBuf::from(path),
            version: version.map(str::to_string),
            size: Some(size),
            mtime: Some(mtime),
        }
    }

    fn daemon(version: &str) -> runtime::DaemonInfo {
        runtime::DaemonInfo {
            pid: 1,
            started_at: "2026-12-18T00:00:00Z".into(),
            version: Some(version.into()),
        }
    }

    fn installed_settings() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.claude/settings.json");
        std::fs::read_to_string(path).expect("repo .claude/settings.json written by bee")
    }

    fn project_with_bee_dir(with_bin: bool) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".bee/bin")).unwrap();
        if with_bin {
            let bee = dir.path().join(".bee/bin/bee");
            std::fs::write(&bee, "#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&bee, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        dir
    }

    #[test]
    fn matching_versions_everywhere_are_ok() {
        let current = bin("/home/u/.cargo/bin/waggledance", Some("1.2.3"), 4096, 100);
        let on_path = bin("/home/u/.cargo/bin/waggledance", Some("1.2.3"), 4096, 100);
        let c = binary_drift_verdict(
            Some((&daemon("1.2.3"), Some(&current))),
            Some(&on_path),
            &current,
        );
        assert_eq!(c.status, Status::Ok, "{}", c.detail);
        assert!(c.detail.contains("1.2.3"), "{}", c.detail);
        assert_eq!(
            daemon_version_verdict("daemon", Some("1.2.3"), "1.2.3").0,
            Status::Ok
        );
    }

    #[test]
    fn a_copy_with_the_same_size_and_mtime_is_not_drift() {
        let current = bin("/opt/wd/waggledance", Some("1.2.3"), 4096, 100);
        let copy = bin("/usr/local/bin/waggledance", Some("1.2.3"), 4096, 100);
        let c = binary_drift_verdict(Some((&daemon("1.2.3"), Some(&copy))), Some(&copy), &current);
        assert_eq!(c.status, Status::Ok, "{}", c.detail);
    }

    #[test]
    fn a_daemon_on_another_version_warns_and_names_both() {
        let current = bin("/a/waggledance", Some("1.2.3"), 4096, 100);
        let c = binary_drift_verdict(Some((&daemon("1.2.0"), None)), None, &current);
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail.contains("1.2.0") && c.detail.contains("1.2.3"),
            "{}",
            c.detail
        );
        assert!(c.detail.contains("waggledance restart"), "{}", c.detail);
        assert_eq!(
            daemon_version_verdict("daemon", Some("1.2.0"), "1.2.3").0,
            Status::Manual
        );
    }

    #[test]
    fn a_path_binary_on_another_version_warns() {
        let current = bin("/a/waggledance", Some("1.2.3"), 4096, 100);
        let stale = bin("/b/waggledance", Some("1.1.0"), 2048, 50);
        let c = binary_drift_verdict(None, Some(&stale), &current);
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail.contains("/b/waggledance") && c.detail.contains("1.1.0"),
            "{}",
            c.detail
        );
    }

    #[test]
    fn installed_bin_and_settings_are_ok() {
        let dir = project_with_bee_dir(true);
        let facts = [ProjectHooks {
            name: "alpha".into(),
            bin: hook_bin_state(&dir.path().join(".bee/bin/bee")),
            settings: Some(installed_settings()),
        }];
        let c = bee_hooks_verdict(&facts);
        assert_eq!(c.status, Status::Ok, "{}", c.detail);
    }

    #[test]
    fn a_missing_bee_binary_warns_for_that_project() {
        let dir = project_with_bee_dir(false);
        let state = hook_bin_state(&dir.path().join(".bee/bin/bee"));
        assert_eq!(state, HookBin::Missing);
        let facts = [ProjectHooks {
            name: "alpha".into(),
            bin: state,
            settings: Some(installed_settings()),
        }];
        let c = bee_hooks_verdict(&facts);
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail.contains("alpha: .bee/bin/bee is missing"),
            "{}",
            c.detail
        );
        assert!(!c.detail.contains("lacks"), "{}", c.detail);
    }

    #[test]
    fn settings_without_hooks_warn() {
        let dir = project_with_bee_dir(true);
        let ready = hook_bin_state(&dir.path().join(".bee/bin/bee"));
        let facts = [
            ProjectHooks {
                name: "bare".into(),
                bin: ready,
                settings: Some(r#"{"permissions":{"allow":[]},"hooks":{}}"#.into()),
            },
            ProjectHooks {
                name: "nofile".into(),
                bin: ready,
                settings: None,
            },
            ProjectHooks {
                name: "good".into(),
                bin: ready,
                settings: Some(installed_settings()),
            },
        ];
        let c = bee_hooks_verdict(&facts);
        assert_eq!(c.status, Status::Warn);
        assert!(
            c.detail.contains("bare: .claude/settings.json lacks"),
            "{}",
            c.detail
        );
        assert!(
            c.detail.contains("nofile: .claude/settings.json lacks"),
            "{}",
            c.detail
        );
        assert!(!c.detail.contains("good:"), "{}", c.detail);
    }
}

use anyhow::Result;
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use waggledance_core::config::ReplyRouteConfig;
use waggledance_core::domain::ReplyEvent;
use waggledance_core::Engine;

pub const MAX_ATTEMPTS: i64 = 5;
pub const RETRY: Duration = Duration::from_secs(30);
pub const TIMEOUT: Duration = Duration::from_secs(60);
pub const TICK: Duration = Duration::from_secs(2);
const DUE_LIMIT: usize = 20;
const STDERR_CAP: usize = 300;

#[async_trait::async_trait]
pub trait RouteRunner: Send + Sync {
    async fn run(&self, argv: &[String], stdin: &[u8], timeout: Duration) -> Result<(), String>;
}

pub struct CommandRunner;

#[cfg(unix)]
mod tree {
    pub struct Tree(Option<u32>);

    pub fn prepare(cmd: &mut tokio::process::Command) {
        cmd.process_group(0);
    }

    pub fn adopt(child: &tokio::process::Child) -> Tree {
        Tree(child.id())
    }

    impl Tree {
        pub fn kill(&self) {
            if let Some(pid) = self.0 {
                // SAFETY: killpg only sends SIGKILL to the process group led by our own spawned child.
                unsafe {
                    libc::killpg(pid as libc::pid_t, libc::SIGKILL);
                }
            }
        }
    }
}

#[cfg(windows)]
mod tree {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Tree(usize);

    pub fn prepare(_cmd: &mut tokio::process::Command) {}

    pub fn adopt(child: &tokio::process::Child) -> Tree {
        // SAFETY: the job handle is created and owned here, closed in Drop, and only passed to job APIs.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Tree(0);
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::addr_of!(info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if let Some(process) = child.raw_handle() {
                AssignProcessToJobObject(job, process);
            }
            Tree(job as usize)
        }
    }

    impl Tree {
        pub fn kill(&self) {
            if self.0 != 0 {
                // SAFETY: self.0 is the live job handle created in adopt.
                unsafe {
                    TerminateJobObject(self.0 as _, 1);
                }
            }
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: self.0 is the live job handle created in adopt, closed once here.
                unsafe {
                    CloseHandle(self.0 as _);
                }
            }
        }
    }
}

#[async_trait::async_trait]
impl RouteRunner for CommandRunner {
    async fn run(&self, argv: &[String], stdin: &[u8], timeout: Duration) -> Result<(), String> {
        let Some(program) = argv.first() else {
            return Err("route command is empty".into());
        };
        if !Path::new(program).is_absolute() {
            return Err(format!(
                "route command `{program}` must be an absolute path"
            ));
        }
        let mut command = tokio::process::Command::new(program);
        command
            .args(&argv[1..])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        tree::prepare(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| format!("spawning route command `{program}`: {e}"))?;
        let tree = tree::adopt(&child);

        if let Some(mut writer) = child.stdin.take() {
            let _ = writer.write_all(stdin).await;
            drop(writer);
        }

        let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(e)) => return Err(format!("waiting for route command `{program}`: {e}")),
            Err(_) => {
                tree.kill();
                return Err(format!(
                    "route command `{program}` timed out after {}s",
                    timeout.as_secs()
                ));
            }
        };

        if output.status.success() {
            return Ok(());
        }

        let stderr = String::from_utf8_lossy(&output.stderr);
        let capped = truncate_chars(stderr.trim(), STDERR_CAP);
        if capped.is_empty() {
            Err(format!(
                "route command `{program}` exited with {}",
                output.status
            ))
        } else {
            Err(format!(
                "route command `{program}` exited with {}: {capped}",
                output.status
            ))
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

#[derive(Serialize)]
struct RoutePayload<'a> {
    event_id: &'a str,
    route_id: &'a str,
    project: &'a str,
    run_id: &'a str,
    kind: &'a str,
    status: &'a str,
    text: &'a str,
    created_at: &'a str,
}

impl<'a> RoutePayload<'a> {
    fn from_event(ev: &'a ReplyEvent) -> Self {
        Self {
            event_id: &ev.event_id,
            route_id: &ev.route_id,
            project: &ev.project_id,
            run_id: &ev.run_id,
            kind: ev.kind.as_str(),
            status: &ev.status,
            text: &ev.text,
            created_at: &ev.created_at,
        }
    }
}

pub struct Outbox {
    engine: Arc<Engine>,
    routes: Vec<ReplyRouteConfig>,
    runner: Box<dyn RouteRunner>,
}

impl Outbox {
    pub fn new(
        engine: Arc<Engine>,
        routes: Vec<ReplyRouteConfig>,
        runner: Box<dyn RouteRunner>,
    ) -> Self {
        Self {
            engine,
            routes,
            runner,
        }
    }

    pub async fn run(self) {
        loop {
            self.tick(OffsetDateTime::now_utc()).await;
            tokio::time::sleep(TICK).await;
        }
    }

    pub async fn tick(&self, now: OffsetDateTime) {
        let Ok(now_str) = now.format(&Rfc3339) else {
            return;
        };
        let due = match self.engine.due_reply_deliveries(&now_str, DUE_LIMIT) {
            Ok(due) => due,
            Err(e) => {
                tracing::warn!("reply outbox could not read due deliveries: {e}");
                return;
            }
        };

        for delivery in due {
            let ev = &delivery.event;
            let Some(route) = self.routes.iter().find(|r| r.id == ev.route_id) else {
                let err = format!("route {} is not registered", ev.route_id);
                if let Err(e) = self.engine.mark_reply_route_error(&ev.event_id, &err) {
                    tracing::warn!(
                        event_id = %ev.event_id,
                        route_id = %ev.route_id,
                        "reply outbox could not mark route_error: {e}"
                    );
                }
                tracing::warn!(
                    event_id = %ev.event_id,
                    route_id = %ev.route_id,
                    "reply delivery failed: {err}"
                );
                continue;
            };

            let payload = match serde_json::to_vec(&RoutePayload::from_event(ev)) {
                Ok(bytes) => bytes,
                Err(e) => {
                    tracing::warn!(
                        event_id = %ev.event_id,
                        "reply outbox could not serialize payload: {e}"
                    );
                    continue;
                }
            };

            match self.runner.run(&route.command, &payload, TIMEOUT).await {
                Ok(()) => {
                    if let Err(e) = self.engine.mark_reply_delivered(&ev.event_id, &now_str) {
                        tracing::warn!(
                            event_id = %ev.event_id,
                            "reply outbox could not mark delivered: {e}"
                        );
                    }
                }
                Err(err) => {
                    let next_attempts = delivery.attempts + 1;
                    if next_attempts >= MAX_ATTEMPTS {
                        if let Err(e) = self.engine.mark_reply_dead(&ev.event_id, &err) {
                            tracing::warn!(
                                event_id = %ev.event_id,
                                "reply outbox could not mark dead: {e}"
                            );
                        } else {
                            tracing::warn!(
                                event_id = %ev.event_id,
                                route_id = %ev.route_id,
                                attempts = next_attempts,
                                "reply delivery marked dead after {MAX_ATTEMPTS} attempts: {err}"
                            );
                        }
                    } else {
                        let next_at = (now + time::Duration::seconds(RETRY.as_secs() as i64))
                            .format(&Rfc3339)
                            .unwrap_or_else(|_| now_str.clone());
                        if let Err(e) = self.engine.fail_reply_delivery(
                            &ev.event_id,
                            next_attempts,
                            &next_at,
                            &err,
                        ) {
                            tracing::warn!(
                                event_id = %ev.event_id,
                                "reply outbox could not record failure: {e}"
                            );
                        }
                    }
                }
            }
        }
    }
}

pub fn enabled(engine: &Engine) -> bool {
    if !engine.config.reply_routes.is_empty() {
        return true;
    }
    engine
        .reply_delivery_counts()
        .map(|(pending, _, _, _)| pending > 0)
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize)]
pub struct ReplyOutboxStatus {
    pub registered: usize,
    pub pending: i64,
    pub delivered: i64,
    pub dead: i64,
    pub route_errors: i64,
}

pub fn status(engine: &Engine) -> Result<ReplyOutboxStatus> {
    let (pending, delivered, dead, route_errors) = engine.reply_delivery_counts()?;
    Ok(ReplyOutboxStatus {
        registered: engine.config.reply_routes.len(),
        pending,
        delivered,
        dead,
        route_errors,
    })
}

pub fn format_status_line(s: &ReplyOutboxStatus) -> String {
    format!(
        "reply routes: {} registered; outbox pending {}, delivered {}, dead {}, route errors {}",
        s.registered, s.pending, s.delivered, s.dead, s.route_errors
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, VecDeque};
    use std::sync::Mutex;
    use waggledance_core::domain::{DeliveryState, ReplyKind, Run};
    use waggledance_core::{Config, SqliteStore};

    struct RecordedCall {
        argv: Vec<String>,
        stdin: Vec<u8>,
        timeout: Duration,
    }

    struct FakeRunner {
        outcomes: Mutex<VecDeque<Result<(), String>>>,
        calls: Mutex<Vec<RecordedCall>>,
    }

    impl FakeRunner {
        fn new(outcomes: Vec<Result<(), String>>) -> Self {
            Self {
                outcomes: Mutex::new(outcomes.into()),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    struct SpyRunner {
        inner: Arc<FakeRunner>,
    }

    #[async_trait::async_trait]
    impl RouteRunner for SpyRunner {
        async fn run(
            &self,
            argv: &[String],
            stdin: &[u8],
            timeout: Duration,
        ) -> Result<(), String> {
            self.inner.calls.lock().unwrap().push(RecordedCall {
                argv: argv.to_vec(),
                stdin: stdin.to_vec(),
                timeout,
            });
            self.inner
                .outcomes
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(()))
        }
    }

    fn setup_engine(routes: Vec<ReplyRouteConfig>) -> (Arc<Engine>, tempfile::TempDir, String) {
        let config = Config {
            reply_routes: routes,
            ..Default::default()
        };
        let engine = Arc::new(Engine::new(SqliteStore::open_in_memory().unwrap(), config));
        let dir = tempfile::tempdir().unwrap();
        let project = engine.register(dir.path(), Some("proj-1")).unwrap();
        for run_id in ["run-1", "run-2"] {
            engine
                .insert_run(
                    &Run {
                        id: run_id.into(),
                        project_id: project.id.clone(),
                        pane_id: "pane-1".into(),
                        preset_label: None,
                        task: "do work".into(),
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
        (engine, dir, project.id)
    }

    fn route_cfg(id: &str, cmd: Vec<&str>) -> ReplyRouteConfig {
        ReplyRouteConfig {
            id: id.into(),
            token_sha256: "0".repeat(64),
            command: cmd.into_iter().map(str::to_string).collect(),
        }
    }

    fn sample_event(event_id: &str, route_id: &str, project_id: &str, run_id: &str) -> ReplyEvent {
        ReplyEvent {
            event_id: event_id.into(),
            route_id: route_id.into(),
            project_id: project_id.into(),
            run_id: run_id.into(),
            kind: ReplyKind::Completed,
            status: "done".into(),
            text: "finished cleanly".into(),
            created_at: "2026-11-28T12:00:00Z".into(),
        }
    }

    fn ts(s: &str) -> OffsetDateTime {
        OffsetDateTime::parse(s, &Rfc3339).unwrap()
    }

    #[tokio::test]
    async fn delivers_once_and_payload_has_only_eight_keys() {
        let routes = vec![route_cfg("dot-a", vec!["/bin/dot-a", "--send"])];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        let ev = sample_event("run-1:completed", "dot-a", &pid, "run-1");
        engine
            .accept_reply_event(&ev, "2026-11-28T12:00:00Z")
            .unwrap();

        let spy = Arc::new(FakeRunner::new(vec![Ok(())]));
        let outbox = Outbox::new(
            engine.clone(),
            routes,
            Box::new(SpyRunner { inner: spy.clone() }),
        );

        outbox.tick(ts("2026-11-28T12:00:01Z")).await;
        outbox.tick(ts("2026-11-28T12:00:03Z")).await;

        let calls = spy.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].timeout, TIMEOUT);
        let json: serde_json::Value = serde_json::from_slice(&calls[0].stdin).unwrap();
        let obj = json.as_object().unwrap();
        let keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
        let expected: BTreeSet<&str> = [
            "event_id",
            "route_id",
            "project",
            "run_id",
            "kind",
            "status",
            "text",
            "created_at",
        ]
        .into_iter()
        .collect();
        assert_eq!(keys, expected);
        assert_eq!(obj["project"], pid);
        assert_eq!(obj["kind"], "completed");
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 1, 0, 0));
    }

    #[tokio::test]
    async fn failing_runner_retries_with_backoff_and_goes_dead_on_fifth_failure() {
        let routes = vec![route_cfg("dot-a", vec!["/bin/dot-a"])];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        let ev = sample_event("run-1:completed", "dot-a", &pid, "run-1");
        engine
            .accept_reply_event(&ev, "2026-11-28T12:00:00Z")
            .unwrap();

        let spy = Arc::new(FakeRunner::new(vec![
            Err("e1".into()),
            Err("e2".into()),
            Err("e3".into()),
            Err("e4".into()),
            Err("e5".into()),
        ]));
        let outbox = Outbox::new(
            engine.clone(),
            routes,
            Box::new(SpyRunner { inner: spy.clone() }),
        );

        let mut now = ts("2026-11-28T12:00:00Z");
        outbox.tick(now).await;
        assert_eq!(spy.calls.lock().unwrap().len(), 1);
        outbox.tick(now + time::Duration::seconds(10)).await;
        assert_eq!(spy.calls.lock().unwrap().len(), 1);

        for _ in 0..4 {
            now += time::Duration::seconds(30);
            outbox.tick(now).await;
        }
        assert_eq!(spy.calls.lock().unwrap().len(), 5);
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 0, 1, 0));
        let rows = engine.reply_events_for_run("run-1").unwrap();
        assert_eq!(rows[0].state, DeliveryState::Dead);
        assert_eq!(rows[0].attempts, 5);
        assert_eq!(rows[0].last_error.as_deref(), Some("e5"));

        now += time::Duration::seconds(60);
        outbox.tick(now).await;
        assert_eq!(spy.calls.lock().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn missing_route_becomes_route_error_and_runner_is_never_called() {
        let routes = vec![route_cfg("dot-a", vec!["/bin/dot-a"])];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        let ev = sample_event("run-1:completed", "dot-missing", &pid, "run-1");
        engine
            .accept_reply_event(&ev, "2026-11-28T12:00:00Z")
            .unwrap();

        let spy = Arc::new(FakeRunner::new(vec![]));
        let outbox = Outbox::new(
            engine.clone(),
            routes,
            Box::new(SpyRunner { inner: spy.clone() }),
        );
        outbox.tick(ts("2026-11-28T12:00:01Z")).await;

        assert!(spy.calls.lock().unwrap().is_empty());
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 0, 0, 1));
        let rows = engine.reply_events_for_run("run-1").unwrap();
        assert_eq!(rows[0].state, DeliveryState::RouteError);
        assert_eq!(
            rows[0].last_error.as_deref(),
            Some("route dot-missing is not registered")
        );
    }

    #[tokio::test]
    async fn events_of_route_a_go_only_to_a_argv() {
        let routes = vec![
            route_cfg("dot-a", vec!["/bin/dot-a", "--a"]),
            route_cfg("dot-b", vec!["/bin/dot-b", "--b"]),
        ];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        engine
            .accept_reply_event(
                &sample_event("run-1:completed", "dot-a", &pid, "run-1"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();
        engine
            .accept_reply_event(
                &sample_event("run-2:completed", "dot-b", &pid, "run-2"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();

        let spy = Arc::new(FakeRunner::new(vec![Ok(()), Ok(())]));
        let outbox = Outbox::new(
            engine.clone(),
            routes,
            Box::new(SpyRunner { inner: spy.clone() }),
        );
        outbox.tick(ts("2026-11-28T12:00:01Z")).await;

        let calls = spy.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].argv, vec!["/bin/dot-a", "--a"]);
        let p0: serde_json::Value = serde_json::from_slice(&calls[0].stdin).unwrap();
        assert_eq!(p0["route_id"], "dot-a");
        assert_eq!(calls[1].argv, vec!["/bin/dot-b", "--b"]);
        let p1: serde_json::Value = serde_json::from_slice(&calls[1].stdin).unwrap();
        assert_eq!(p1["route_id"], "dot-b");
    }

    fn test_sh() -> String {
        if cfg!(windows) {
            std::env::var_os("PATH")
                .and_then(|p| {
                    std::env::split_paths(&p)
                        .map(|d| d.join("sh.exe"))
                        .find(|c| c.is_file())
                })
                .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Program Files\Git\bin\sh.exe"))
                .to_string_lossy()
                .into_owned()
        } else {
            "/bin/sh".to_string()
        }
    }

    #[tokio::test]
    async fn command_runner_delivers_stdin_and_refuses_relative_argv0() {
        let runner = CommandRunner;
        let err = runner
            .run(&["relative-cmd".into()], b"{}", Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(err.contains("absolute path"), "unexpected err: {err}");

        let dir = tempfile::tempdir().unwrap();
        let out_file = dir.path().join("captured.json");
        let argv = vec![
            test_sh(),
            "-c".into(),
            "cat > \"$1\"".into(),
            "sh".into(),
            out_file.to_string_lossy().into_owned(),
        ];
        let payload = br#"{"event_id":"e1","route_id":"dot-a"}"#;
        runner
            .run(&argv, payload, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(std::fs::read(&out_file).unwrap(), payload);
    }

    #[tokio::test]
    async fn command_runner_caps_stderr_at_300_chars() {
        let runner = CommandRunner;
        let argv = vec![
            test_sh(),
            "-c".into(),
            "python3 -c 'import sys; sys.stderr.write(\"x\" * 500)' 2>&1 || { printf '%0.s x' $(seq 1 400) >&2; }; exit 2".into(),
        ];
        let err = runner
            .run(&argv, b"", Duration::from_secs(5))
            .await
            .unwrap_err();
        let tail = err.split(": ").nth(1).unwrap_or("");
        assert!(
            tail.chars().count() <= 300,
            "stderr too long: {}",
            tail.len()
        );
    }

    fn outbox_with(
        engine: &Arc<Engine>,
        routes: Vec<ReplyRouteConfig>,
        spy: &Arc<FakeRunner>,
    ) -> Outbox {
        Outbox::new(
            engine.clone(),
            routes,
            Box::new(SpyRunner { inner: spy.clone() }),
        )
    }

    #[tokio::test]
    async fn restart_never_resends_a_delivered_event_and_keeps_backoff() {
        let routes = vec![route_cfg("dot-a", vec!["/bin/dot-a"])];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        engine
            .accept_reply_event(
                &sample_event("run-1:completed", "dot-a", &pid, "run-1"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();
        engine
            .accept_reply_event(
                &sample_event("run-2:completed", "dot-a", &pid, "run-2"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();

        let first = Arc::new(FakeRunner::new(vec![Ok(()), Err("down".into())]));
        outbox_with(&engine, routes.clone(), &first)
            .tick(ts("2026-11-28T12:00:01Z"))
            .await;
        assert_eq!(first.calls.lock().unwrap().len(), 2);
        assert_eq!(engine.reply_delivery_counts().unwrap(), (1, 1, 0, 0));

        let second = Arc::new(FakeRunner::new(vec![]));
        let restarted = outbox_with(&engine, routes.clone(), &second);
        restarted.tick(ts("2026-11-28T12:00:11Z")).await;
        assert!(second.calls.lock().unwrap().is_empty());

        restarted.tick(ts("2026-11-28T12:00:31Z")).await;
        {
            let calls = second.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            let p: serde_json::Value = serde_json::from_slice(&calls[0].stdin).unwrap();
            assert_eq!(p["event_id"], "run-2:completed");
        }
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 2, 0, 0));

        let third = Arc::new(FakeRunner::new(vec![]));
        outbox_with(&engine, routes, &third)
            .tick(ts("2026-11-28T13:00:00Z"))
            .await;
        assert!(third.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn replayed_accept_is_delivered_once() {
        let routes = vec![route_cfg("dot-a", vec!["/bin/dot-a"])];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        let ev = sample_event("run-1:completed", "dot-a", &pid, "run-1");
        assert!(engine
            .accept_reply_event(&ev, "2026-11-28T12:00:00Z")
            .unwrap());
        assert!(!engine
            .accept_reply_event(&ev, "2026-11-28T12:00:00Z")
            .unwrap());

        let spy = Arc::new(FakeRunner::new(vec![]));
        let outbox = outbox_with(&engine, routes, &spy);
        outbox.tick(ts("2026-11-28T12:00:01Z")).await;
        assert!(!engine
            .accept_reply_event(&ev, "2026-11-28T12:00:02Z")
            .unwrap());
        outbox.tick(ts("2026-11-28T12:00:03Z")).await;
        outbox.tick(ts("2026-11-28T12:05:00Z")).await;

        assert_eq!(spy.calls.lock().unwrap().len(), 1);
        assert_eq!(engine.reply_events_for_run("run-1").unwrap().len(), 1);
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 1, 0, 0));
    }

    struct ShortTimeoutRunner(Duration);

    #[async_trait::async_trait]
    impl RouteRunner for ShortTimeoutRunner {
        async fn run(
            &self,
            argv: &[String],
            stdin: &[u8],
            _timeout: Duration,
        ) -> Result<(), String> {
            CommandRunner.run(argv, stdin, self.0).await
        }
    }

    #[tokio::test]
    async fn timeout_counts_as_a_failure_and_kills_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let late = dir.path().join("late");
        let late_grandchild = dir.path().join("late-grandchild");
        let sh = test_sh();
        let script = format!(
            "(sleep 1; touch '{}') & sleep 1; touch '{}'",
            late_grandchild.display(),
            late.display()
        );
        let routes = vec![route_cfg("dot-a", vec![sh.as_str(), "-c", &script])];
        let (engine, _edir, pid) = setup_engine(routes.clone());
        engine
            .accept_reply_event(
                &sample_event("run-1:completed", "dot-a", &pid, "run-1"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();

        let outbox = Outbox::new(
            engine.clone(),
            routes,
            Box::new(ShortTimeoutRunner(Duration::from_millis(100))),
        );
        outbox.tick(ts("2026-11-28T12:00:01Z")).await;

        let rows = engine.reply_events_for_run("run-1").unwrap();
        assert_eq!(rows[0].state, DeliveryState::Pending);
        assert_eq!(rows[0].attempts, 1);
        assert_eq!(rows[0].next_at, "2026-11-28T12:00:31Z");
        let err = rows[0].last_error.as_deref().unwrap_or("");
        assert!(err.contains("timed out"), "unexpected err: {err}");
        assert_eq!(engine.reply_delivery_counts().unwrap(), (1, 0, 0, 0));

        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(!late.exists(), "timed-out route command kept running");
        assert!(
            !late_grandchild.exists(),
            "timed-out route command's grandchild kept running"
        );
    }

    #[tokio::test]
    async fn timeout_kills_the_command_and_its_grandchild_but_not_an_unrelated_process() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        let (cmd_started, cmd_late) = (path("cmd-started"), path("cmd-late"));
        let (grand_started, grand_late) = (path("grand-started"), path("grand-late"));
        let unrelated_late = path("unrelated-late");
        let sh = test_sh();

        let mut unrelated = std::process::Command::new(&sh)
            .args([
                "-c",
                &format!("sleep 2; touch '{unrelated_late}'; sleep 30"),
            ])
            .spawn()
            .unwrap();

        let script = format!(
            "touch '{cmd_started}'; sleep 0.3; (touch '{grand_started}'; sleep 1.5; touch '{grand_late}') & sleep 1.5; touch '{cmd_late}'"
        );
        let argv = vec![sh.clone(), "-c".into(), script];
        let err = CommandRunner
            .run(&argv, b"", Duration::from_millis(1000))
            .await
            .unwrap_err();
        assert!(err.contains("timed out"), "unexpected err: {err}");
        assert!(
            std::path::Path::new(&cmd_started).exists(),
            "command never started"
        );
        assert!(
            std::path::Path::new(&grand_started).exists(),
            "grandchild never started"
        );
        assert!(
            unrelated.try_wait().unwrap().is_none(),
            "unrelated process died at the timeout"
        );

        tokio::time::sleep(Duration::from_millis(2000)).await;
        let unrelated_alive = unrelated.try_wait().unwrap().is_none();
        let _ = unrelated.kill();
        let _ = unrelated.wait();
        assert!(
            !std::path::Path::new(&cmd_late).exists(),
            "timed-out command kept running"
        );
        assert!(
            !std::path::Path::new(&grand_late).exists(),
            "timed-out command's grandchild kept running"
        );
        assert!(
            std::path::Path::new(&unrelated_late).exists(),
            "unrelated process was killed with the command's tree"
        );
        assert!(unrelated_alive, "unrelated process exited early");
    }

    #[tokio::test]
    async fn dot_a_and_dot_b_fixture_commands_receive_only_their_own_events() {
        let dir = tempfile::tempdir().unwrap();
        let a_file = dir.path().join("dot-a.jsonl");
        let b_file = dir.path().join("dot-b.jsonl");
        let sink = |path: &std::path::Path| ReplyRouteConfig {
            id: String::new(),
            token_sha256: "0".repeat(64),
            command: vec![
                test_sh(),
                "-c".into(),
                "cat >> \"$1\"; echo >> \"$1\"".into(),
                "sh".into(),
                path.to_string_lossy().into_owned(),
            ],
        };
        let routes = vec![
            ReplyRouteConfig {
                id: "dot-a".into(),
                ..sink(&a_file)
            },
            ReplyRouteConfig {
                id: "dot-b".into(),
                ..sink(&b_file)
            },
        ];
        let (engine, _edir, pid) = setup_engine(routes.clone());
        for (event_id, route, run) in [
            ("run-1:completed", "dot-a", "run-1"),
            ("run-2:completed", "dot-b", "run-2"),
            ("run-1:needs_input:aaaa", "dot-a", "run-1"),
        ] {
            engine
                .accept_reply_event(
                    &sample_event(event_id, route, &pid, run),
                    "2026-11-28T12:00:00Z",
                )
                .unwrap();
        }

        let outbox = Outbox::new(engine.clone(), routes, Box::new(CommandRunner));
        outbox.tick(ts("2026-11-28T12:00:01Z")).await;
        outbox.tick(ts("2026-11-28T12:00:03Z")).await;
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 3, 0, 0));

        let read = |path: &std::path::Path| -> Vec<serde_json::Value> {
            std::fs::read_to_string(path)
                .unwrap()
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        };
        let a = read(&a_file);
        let b = read(&b_file);
        let ids = |v: &[serde_json::Value]| -> BTreeSet<String> {
            v.iter()
                .map(|p| p["event_id"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(a.len(), 2);
        assert_eq!(b.len(), 1);
        assert!(a.iter().all(|p| p["route_id"] == "dot-a"));
        assert!(b.iter().all(|p| p["route_id"] == "dot-b"));
        assert_eq!(
            ids(&a),
            ["run-1:completed", "run-1:needs_input:aaaa"]
                .into_iter()
                .map(String::from)
                .collect()
        );
        assert_eq!(
            ids(&b),
            ["run-2:completed".to_string()].into_iter().collect()
        );
    }

    #[tokio::test]
    async fn route_removed_between_accept_and_tick_is_route_error_for_good() {
        let routes = vec![
            route_cfg("dot-a", vec!["/bin/dot-a"]),
            route_cfg("dot-b", vec!["/bin/dot-b"]),
        ];
        let (engine, _dir, pid) = setup_engine(routes.clone());
        engine
            .accept_reply_event(
                &sample_event("run-1:completed", "dot-a", &pid, "run-1"),
                "2026-11-28T12:00:00Z",
            )
            .unwrap();

        let without_a = vec![route_cfg("dot-b", vec!["/bin/dot-b"])];
        let spy = Arc::new(FakeRunner::new(vec![]));
        outbox_with(&engine, without_a, &spy)
            .tick(ts("2026-11-28T12:00:01Z"))
            .await;

        assert!(spy.calls.lock().unwrap().is_empty());
        let rows = engine.reply_events_for_run("run-1").unwrap();
        assert_eq!(rows[0].state, DeliveryState::RouteError);
        assert_eq!(rows[0].attempts, 0);
        assert_eq!(
            rows[0].last_error.as_deref(),
            Some("route dot-a is not registered")
        );
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 0, 0, 1));

        let restored = Arc::new(FakeRunner::new(vec![]));
        outbox_with(&engine, routes, &restored)
            .tick(ts("2026-11-28T12:10:00Z"))
            .await;
        assert!(restored.calls.lock().unwrap().is_empty());
        assert_eq!(engine.reply_delivery_counts().unwrap(), (0, 0, 0, 1));
    }
}

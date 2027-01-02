//! waggledance — a supervisor for AI agent workflows.

mod agent_cli;
mod board;
mod cli;
mod continuation;
mod daemon;
mod delivery;
mod discovery;
mod doctor;
mod facts;
mod goals;
mod heartbeat;
mod herdr;
mod hold;
mod intake;
mod mail;
mod mcp;
mod nightly;
mod notify;
mod orchestrate;
mod ownership;
mod panes;
mod paseo;
mod reaper;
mod reconcile;
mod reply;
mod report;
mod review;
mod routing;
mod runtime;
mod service;
mod setup;
mod supervisor;
mod takeover;
mod trigger;
mod upkeep;
mod verification;
mod wake;
mod watcher;
mod worktree_sweep;

use clap::Parser;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

const PASEO_RETRY: Duration = Duration::from_secs(10);

type PaseoProbe = Arc<dyn Fn(&waggledance_core::config::PaseoConfig) -> bool + Send + Sync>;

struct PaseoGate {
    handle: JoinHandle<()>,
    ready: watch::Receiver<bool>,
}

async fn wait_for_paseo(
    config: waggledance_core::config::PaseoConfig,
    probe: PaseoProbe,
    retry: Duration,
    ready: watch::Sender<bool>,
) {
    let mut failures: u32 = 0;
    loop {
        let (probe, config) = (probe.clone(), config.clone());
        let up = tokio::task::spawn_blocking(move || probe(&config))
            .await
            .unwrap_or(false);
        if up {
            if failures > 0 {
                tracing::info!(
                    failures,
                    "Paseo answers after {failures} failed probe(s); starting delivery and heartbeat"
                );
            }
            let _ = ready.send(true);
            return;
        }
        if failures == 0 {
            tracing::warn!(
                "Paseo is not answering yet; delivery and heartbeat wait for it, probing every {}s",
                retry.as_secs()
            );
        }
        failures = failures.saturating_add(1);
        tokio::time::sleep(retry).await;
    }
}

async fn after_paseo(
    mut ready: watch::Receiver<bool>,
    started: Arc<AtomicU64>,
    task: impl std::future::Future<Output = ()>,
) {
    if ready.wait_for(|up| *up).await.is_err() {
        return;
    }
    started.fetch_add(1, Ordering::SeqCst);
    task.await;
}

fn main() {
    // MCP speaks JSON-RPC on stdout; keep tracing on stderr and quiet by default.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "waggledance=info,warn".into()),
        )
        .init();

    waggledance_core::usage::set_local_offset_secs(
        time::UtcOffset::current_local_offset()
            .map(|o| o.whole_seconds())
            .unwrap_or(0),
    );
    let cli = cli::Cli::parse();
    if let Err(e) = cli::run(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

/// D7's live-controllable pair: the herdr supervisor and the status
/// watcher/notifier, reconciled against a [`waggledance_core::config::TerminalConfig`]
/// on every switch write (the config reload) and once at
/// startup (`daemon::serve`) — so flipping a switch takes effect
/// immediately, with **no restart**, and turning one off stops exactly the
/// task it started. This is the only place either module (agent-terminal-17)
/// is ever constructed: [`reconcile`](Self::reconcile) is the single
/// switch-on path, and it is a pure function of the `cfg` it is given — a
/// default `TerminalConfig` (both switches off) drives both branches below
/// to their `(false, false)` arm, which spawns nothing.
///
/// Turning a switch off is not just bookkeeping (agent-terminal-21's fix):
/// `reconcile_supervisor`/`reconcile_notify` cancel the running task
/// (`cancel` flag, checked by the supervisor immediately before its one
/// side-effecting spawn call — `supervisor::Supervisor::check_once`) *and*
/// keep its `JoinHandle` around so the next switch-on waits for it to
/// actually finish before starting a new one — closing the window where a
/// rapid off-then-on could otherwise leave two tasks briefly able to act at
/// once. `supervisor_running`/`notify_running` report this manager's own
/// bookkeeping (a slot holding a task); `supervisor_ticks`/`notify_ticks`
/// report a real, externally observable side effect of the task actually
/// still looping — the second pair is what proves "off" really stopped the
/// task rather than merely emptying a slot (see this cell's trace for the
/// red/green mutation that tells them apart).
#[derive(Default)]
pub struct TerminalBackground {
    supervisor: Mutex<Option<CancellableTask>>,
    notify: Mutex<Option<JoinHandle<()>>>,
    /// board-run-reaper: the third background task, same shape as the other
    /// two — a slot, a cancel flag, and a tick counter.
    reaper: Mutex<Option<CancellableTask>>,
    /// observer-tick-trigger: the fourth background task, same shape again.
    trigger: Mutex<Option<CancellableTask>>,
    /// The trigger's D4a inbox, handed to the reaper at construction so every
    /// sweep verdict reaches it (`reaper::Reaper::run`'s `verdicts`
    /// parameter). `None` whenever the trigger is off, which is what makes a
    /// terminal-family-off or trigger-off install cost the reaper exactly
    /// nothing. `reconcile` reconciles the trigger BEFORE the reaper so this
    /// slot is already correct when the reaper reads it.
    trigger_verdicts: Mutex<Option<tokio::sync::mpsc::UnboundedSender<(String, reaper::Verdict)>>>,
    /// The notification store handed down to the dispatch path while
    /// notifications are enabled (D6/dbn-3). `None` when notifications
    /// are disabled.
    notify_store: delivery::NotifySlot,
    delivery: Mutex<Option<JoinHandle<()>>>,
    wake: Mutex<Option<JoinHandle<()>>>,
    reply: Mutex<Option<JoinHandle<()>>>,
    heartbeat: Mutex<Option<JoinHandle<()>>>,
    paseo_gate: Mutex<Option<PaseoGate>>,
    paseo_probe: Mutex<Option<(PaseoProbe, Duration)>>,
    delivery_starts: Arc<AtomicU64>,
    heartbeat_starts: Arc<AtomicU64>,
    #[cfg(test)]
    stub_paseo_loops: AtomicBool,
    intake: Mutex<Option<JoinHandle<()>>>,
    upkeep: Mutex<Option<JoinHandle<()>>>,
    daily_upkeep: Mutex<Option<JoinHandle<()>>>,
    /// The most recently stopped task's handle, kept only until the next
    /// switch-on has waited for it to finish.
    supervisor_stopping: Mutex<Option<JoinHandle<()>>>,
    notify_stopping: Mutex<Option<JoinHandle<()>>>,
    reaper_stopping: Mutex<Option<JoinHandle<()>>>,
    trigger_stopping: Mutex<Option<JoinHandle<()>>>,
    /// Incremented once per completed health check while the supervisor
    /// task is actually running — a real side effect, not bookkeeping.
    supervisor_ticks: Arc<AtomicU64>,
    /// Incremented once per completed poll cycle while the notify task is
    /// actually running.
    notify_ticks: Arc<AtomicU64>,
    /// Incremented once per completed sweep while the reaper task is
    /// actually running.
    reaper_ticks: Arc<AtomicU64>,
    /// Incremented once per completed poll while the trigger task is
    /// actually running.
    trigger_ticks: Arc<AtomicU64>,
    /// Whether the reaper currently running was constructed WITH the
    /// trigger's verdict inbox. The inbox is a construction-time parameter,
    /// so this is what tells "already running, leave it" apart from "already
    /// running, but wired for the other configuration".
    reaper_verdicts_armed: AtomicBool,
    /// The same question for the trigger's own D10 dry-run mode.
    trigger_dry_run_armed: AtomicBool,
}

/// A live background task plus the flag that lets its owner cancel the next
/// side-effecting step immediately, without waiting for `abort()` to land at
/// the task's next `.await` point. Shared by the supervisor (whose
/// side effect is spawning herdr) and the reaper (whose side effect is
/// closing a finished run's pane).
struct CancellableTask {
    handle: JoinHandle<()>,
    cancel: Arc<AtomicBool>,
}

impl TerminalBackground {
    pub fn new() -> Self {
        Self::default()
    }

    /// True while the supervisor task is live in this manager's own
    /// bookkeeping — queried by tests and available to a settings surface
    /// wanting to show "running" rather than only the stored switch value.
    pub fn supervisor_running(&self) -> bool {
        self.supervisor.lock().unwrap().is_some()
    }

    /// True while the notify (watcher + drain) task is live.
    pub fn notify_running(&self) -> bool {
        self.notify.lock().unwrap().is_some()
    }

    /// True while the board run reaper's sweep task is live.
    pub fn reaper_running(&self) -> bool {
        self.reaper.lock().unwrap().is_some()
    }

    /// True while the observer-tick trigger's task is live.
    pub fn trigger_running(&self) -> bool {
        self.trigger.lock().unwrap().is_some()
    }

    /// The notification store available to the dispatch path while the notify
    /// switch is on (D6/dbn-3). Returns `None` when notifications are
    /// disabled so no alerts are raised or enqueued outside the opt-in switch.
    pub fn notify_store(&self) -> Option<Arc<waggledance_core::notify_store::NotifyStore>> {
        self.notify_store.lock().unwrap().clone()
    }

    /// How many health checks the supervisor task has actually completed —
    /// a real side effect of the loop still running, unlike
    /// [`supervisor_running`](Self::supervisor_running)'s bookkeeping.
    /// Only this module's own tests read it today.
    #[cfg(test)]
    fn supervisor_ticks(&self) -> u64 {
        self.supervisor_ticks.load(Ordering::SeqCst)
    }

    /// How many poll cycles the notify task has actually completed. Only
    /// this module's own tests read it today.
    #[cfg(test)]
    fn notify_ticks(&self) -> u64 {
        self.notify_ticks.load(Ordering::SeqCst)
    }

    /// How many sweeps the reaper task has actually completed — the same
    /// "real side effect, not bookkeeping" counter as the two above.
    #[cfg(test)]
    fn reaper_ticks(&self) -> u64 {
        self.reaper_ticks.load(Ordering::SeqCst)
    }

    /// How many polls the observer-tick trigger has actually completed —
    /// same counter contract as the three above. Only this module's own
    /// tests read it today.
    #[cfg(test)]
    fn trigger_ticks(&self) -> u64 {
        self.trigger_ticks.load(Ordering::SeqCst)
    }

    /// Start what `cfg` says should be running and isn't; stop (abort) what
    /// is running and shouldn't be. A switch already in the state `cfg`
    /// wants is left untouched — flipping the *other* switch never disturbs
    /// this one, and flipping the same switch on twice in a row is a no-op
    /// the second time.
    ///
    /// `telegram` is `Some((token, chat_id))` only when both halves of the
    /// notify destination/credential are configured (`daemon::telegram_credentials`)
    /// — `None` falls back to `notify::NullNotifier`, which only logs, so a
    /// configuration missing either half never attempts a delivery even
    /// with the switch on.
    pub fn reconcile(
        &self,
        cfg: &waggledance_core::config::TerminalConfig,
        herdr: Arc<dyn herdr::Herdr>,
        notify_store: Arc<waggledance_core::notify_store::NotifyStore>,
        telegram: Option<(String, String)>,
        engine: Option<Arc<waggledance_core::Engine>>,
    ) {
        self.reconcile_supervisor(cfg.supervisor_enabled, herdr.clone());
        // observer-tick-trigger: reconciled BEFORE the reaper, and only for
        // that reason — the reaper is constructed with the trigger's D4a
        // inbox, so the inbox has to be armed (or cleared) first.
        self.reconcile_trigger(cfg, herdr.clone(), engine.clone());
        // board-run-reaper: mastered by the terminal family switch on top of
        // its own, unlike the two above — the reaper's own switch defaults
        // ON, so `enabled` is what keeps a terminal-family-off install from
        // sweeping anything at all.
        self.reconcile_reaper(
            cfg.enabled && cfg.reaper_enabled,
            herdr.clone(),
            engine.clone(),
        );
        let paseo = engine
            .clone()
            .filter(|e| e.config.paseo.enabled != Some(false));
        let ready = self.reconcile_paseo_gate(paseo.clone());
        self.reconcile_delivery(paseo.clone(), ready.clone());
        self.reconcile_wake(engine.clone().filter(|e| wake::enabled(e)));
        self.reconcile_reply(engine.clone().filter(|e| reply::enabled(e)));
        self.reconcile_heartbeat(paseo.filter(|e| wake::enabled(e)), ready);
        self.reconcile_intake(
            engine.clone().filter(|e| {
                e.config.intake.enabled && !e.config.intake.user_email.trim().is_empty()
            }),
            telegram.clone(),
        );
        self.reconcile_upkeep(engine.clone().filter(|e| upkeep::enabled(&e.config)));
        self.reconcile_daily_upkeep(
            engine
                .clone()
                .filter(|e| matches!(upkeep::daily(&e.config), upkeep::Daily::On(_))),
            telegram.clone(),
        );
        self.reconcile_notify(cfg.notify_enabled, herdr, notify_store, telegram, engine);
    }

    fn reconcile_intake(
        &self,
        engine: Option<Arc<waggledance_core::Engine>>,
        telegram: Option<(String, String)>,
    ) {
        let mut slot = self.intake.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some(engine), None) => {
                *slot = Some(tokio::spawn(intake::run(engine, notifier_for(telegram))))
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    fn reconcile_upkeep(&self, engine: Option<Arc<waggledance_core::Engine>>) {
        let mut slot = self.upkeep.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some(engine), None) => *slot = Some(tokio::spawn(upkeep::run(engine))),
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    fn reconcile_daily_upkeep(
        &self,
        engine: Option<Arc<waggledance_core::Engine>>,
        telegram: Option<(String, String)>,
    ) {
        let mut slot = self.daily_upkeep.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some(engine), None) => {
                *slot = Some(tokio::spawn(upkeep::run_daily(
                    engine,
                    notifier_for(telegram),
                )))
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    #[cfg(test)]
    fn daily_upkeep_running(&self) -> bool {
        self.daily_upkeep.lock().unwrap().is_some()
    }

    #[cfg(test)]
    fn upkeep_running(&self) -> bool {
        self.upkeep.lock().unwrap().is_some()
    }

    #[cfg(test)]
    fn intake_running(&self) -> bool {
        self.intake.lock().unwrap().is_some()
    }

    fn reconcile_paseo_gate(
        &self,
        engine: Option<Arc<waggledance_core::Engine>>,
    ) -> Option<watch::Receiver<bool>> {
        let mut slot = self.paseo_gate.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(gate)) => {
                let ready = gate.ready.clone();
                *slot = Some(gate);
                Some(ready)
            }
            (Some(engine), None) => {
                let (probe, retry) =
                    self.paseo_probe.lock().unwrap().clone().unwrap_or_else(|| {
                        let probe: PaseoProbe = Arc::new(paseo::paseo_available);
                        (probe, PASEO_RETRY)
                    });
                let (tx, ready) = watch::channel(false);
                let handle = tokio::spawn(wait_for_paseo(
                    engine.config.paseo.clone(),
                    probe,
                    retry,
                    tx,
                ));
                *slot = Some(PaseoGate {
                    handle,
                    ready: ready.clone(),
                });
                Some(ready)
            }
            (None, Some(gate)) => {
                gate.handle.abort();
                None
            }
            (None, None) => None,
        }
    }

    #[cfg(test)]
    fn set_paseo_probe(&self, probe: PaseoProbe, retry: Duration) {
        *self.paseo_probe.lock().unwrap() = Some((probe, retry));
        self.stub_paseo_loops.store(true, Ordering::SeqCst);
    }

    fn paseo_loop(
        &self,
        task: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        #[cfg(test)]
        if self.stub_paseo_loops.load(Ordering::SeqCst) {
            drop(task);
            return Box::pin(std::future::pending());
        }
        Box::pin(task)
    }

    #[cfg(test)]
    fn paseo_gate_running(&self) -> bool {
        self.paseo_gate
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|g| !g.handle.is_finished())
    }

    #[cfg(test)]
    fn delivery_starts(&self) -> u64 {
        self.delivery_starts.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    fn heartbeat_starts(&self) -> u64 {
        self.heartbeat_starts.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    fn delivery_alive(&self) -> bool {
        self.delivery
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|h| !h.is_finished())
    }

    #[cfg(test)]
    fn heartbeat_alive(&self) -> bool {
        self.heartbeat
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|h| !h.is_finished())
    }

    fn reconcile_delivery(
        &self,
        engine: Option<Arc<waggledance_core::Engine>>,
        ready: Option<watch::Receiver<bool>>,
    ) {
        let mut slot = self.delivery.lock().unwrap();
        match (engine.zip(ready), slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some((engine, ready)), None) => {
                let task = delivery::Delivery::new(
                    Arc::new(paseo::PaseoCli::new(&engine.config.paseo)),
                    engine,
                    waggledance_core::config::resolve_data_dir(None),
                    self.notify_store.clone(),
                );
                *slot = Some(tokio::spawn(after_paseo(
                    ready,
                    self.delivery_starts.clone(),
                    self.paseo_loop(task.run()),
                )));
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    #[cfg(test)]
    fn delivery_running(&self) -> bool {
        self.delivery.lock().unwrap().is_some()
    }

    fn reconcile_wake(&self, engine: Option<Arc<waggledance_core::Engine>>) {
        let mut slot = self.wake.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some(engine), None) => {
                let task = wake::Wake::new(
                    engine,
                    std::path::PathBuf::from("/proc"),
                    |argv: Vec<String>| async move { wake::cli_run(&argv).await },
                );
                *slot = Some(tokio::spawn(task.run()));
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    #[cfg(test)]
    fn wake_running(&self) -> bool {
        self.wake.lock().unwrap().is_some()
    }

    fn reconcile_reply(&self, engine: Option<Arc<waggledance_core::Engine>>) {
        let mut slot = self.reply.lock().unwrap();
        match (engine, slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some(engine), None) => {
                let routes = engine.config.reply_routes.clone();
                let task = reply::Outbox::new(engine, routes, Box::new(reply::CommandRunner));
                *slot = Some(tokio::spawn(task.run()));
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    #[cfg(test)]
    fn reply_running(&self) -> bool {
        self.reply.lock().unwrap().is_some()
    }

    fn reconcile_heartbeat(
        &self,
        engine: Option<Arc<waggledance_core::Engine>>,
        ready: Option<watch::Receiver<bool>>,
    ) {
        let mut slot = self.heartbeat.lock().unwrap();
        match (engine.zip(ready), slot.take()) {
            (Some(_), Some(running)) => *slot = Some(running),
            (Some((engine, ready)), None) => {
                let task = heartbeat::Heartbeat::new(
                    Arc::new(paseo::PaseoCli::new(&engine.config.paseo)),
                    engine,
                    waggledance_core::config::resolve_data_dir(None),
                );
                *slot = Some(tokio::spawn(after_paseo(
                    ready,
                    self.heartbeat_starts.clone(),
                    self.paseo_loop(task.run()),
                )));
            }
            (None, Some(running)) => running.abort(),
            (None, None) => {}
        }
    }

    #[cfg(test)]
    fn heartbeat_running(&self) -> bool {
        self.heartbeat.lock().unwrap().is_some()
    }

    fn reconcile_reaper(
        &self,
        enabled: bool,
        control: Arc<dyn herdr::Herdr>,
        engine: Option<Arc<waggledance_core::Engine>>,
    ) {
        self.reconcile_reaper_with_timings(
            enabled,
            control,
            engine,
            reaper::SWEEP_INTERVAL,
            reaper::GRACE_WINDOW,
        );
    }

    /// `interval`/`grace` are parameterized only so a test can drive the
    /// sweep fast enough to observe real ticks; every production call goes
    /// through [`reconcile_reaper`](Self::reconcile_reaper)'s fixed values.
    ///
    /// A `None` engine switches the reaper off no matter what the config
    /// says: the sweep reads and writes the run ledger, and there is no
    /// ledger to sweep without one.
    ///
    /// The trigger's D4a inbox (`self.trigger_verdicts`) is read here rather
    /// than passed in, so every existing caller — production and test —
    /// keeps its own signature and gets `None`, which is the pre-trigger
    /// behaviour byte for byte.
    fn reconcile_reaper_with_timings(
        &self,
        enabled: bool,
        control: Arc<dyn herdr::Herdr>,
        engine: Option<Arc<waggledance_core::Engine>>,
        interval: Duration,
        grace: Duration,
    ) {
        let enabled = enabled && engine.is_some();
        let verdicts = self.trigger_verdicts.lock().unwrap().clone();
        let want_verdicts = verdicts.is_some();
        let mut slot = self.reaper.lock().unwrap();
        let running = slot.take();
        // A sweep already running with the WRONG verdict wiring is restarted
        // rather than left alone: the inbox is a construction-time
        // parameter, so arming the trigger while the reaper is already
        // sweeping can only reach it through a fresh task. Same wiring,
        // still running: untouched, exactly as before.
        if enabled
            && running.is_some()
            && self.reaper_verdicts_armed.load(Ordering::SeqCst) == want_verdicts
        {
            *slot = running;
            return;
        }
        if let Some(existing) = running {
            // Cancel first — checked by the sweep immediately before the
            // one call that can close a pane — then abort, keeping the
            // handle so the next switch-on waits for this one to be gone.
            existing.cancel.store(true, Ordering::SeqCst);
            existing.handle.abort();
            *self.reaper_stopping.lock().unwrap() = Some(existing.handle);
        }
        if !enabled {
            return;
        }
        let Some(engine) = engine else { return };
        let previous = self.reaper_stopping.lock().unwrap().take();
        let cancelled = Arc::new(AtomicBool::new(false));
        let sweep =
            reaper::Reaper::with_cancel_flag(control, engine, interval, grace, cancelled.clone());
        let ticks = self.reaper_ticks.clone();
        let handle = tokio::spawn(async move {
            if let Some(prev) = previous {
                let _ = prev.await;
            }
            sweep.run(ticks, verdicts).await;
        });
        self.reaper_verdicts_armed
            .store(want_verdicts, Ordering::SeqCst);
        *slot = Some(CancellableTask {
            handle,
            cancel: cancelled,
        });
    }

    /// observer-tick-trigger (D6): the same reconcile shape as the three
    /// tasks above — mastered by the terminal family switch on top of its
    /// own like the reaper, and switched off entirely by a `None` engine,
    /// since every gate it applies (the run ledger, the project registry,
    /// D7's per-project consent bit) is read through one.
    ///
    /// Takes the whole `TerminalConfig` rather than a resolved `bool`
    /// because it owns the one cross-switch check in this section: the
    /// reaper is the only thing that reclaims a dispatched observation tick
    /// whose pane wedges, so arming this task with the reaper off is a legal
    /// configuration that leaks one stuck pane per stuck tick. Legal, and
    /// never silent.
    fn reconcile_trigger(
        &self,
        cfg: &waggledance_core::config::TerminalConfig,
        control: Arc<dyn herdr::Herdr>,
        engine: Option<Arc<waggledance_core::Engine>>,
    ) {
        if let Some(warning) = trigger::lifecycle_warning(cfg) {
            tracing::warn!("{warning}");
        }
        self.reconcile_trigger_with_timings(
            cfg.enabled && cfg.trigger_enabled,
            cfg.trigger_dry_run,
            control,
            engine,
            trigger::TRIGGER_POLL_INTERVAL,
            trigger::TRIGGER_DISPATCH_COOLDOWN,
        );
    }

    /// `interval`/`cooldown` are parameterized for the same reason as
    /// [`reconcile_reaper_with_timings`](Self::reconcile_reaper_with_timings):
    /// only so a test can drive the loop fast enough to observe real ticks.
    ///
    /// Switching on is also what arms `self.trigger_verdicts`, the D4a inbox
    /// the reaper is constructed with — which is why `reconcile` runs this
    /// before `reconcile_reaper`.
    fn reconcile_trigger_with_timings(
        &self,
        enabled: bool,
        dry_run: bool,
        control: Arc<dyn herdr::Herdr>,
        engine: Option<Arc<waggledance_core::Engine>>,
        interval: Duration,
        cooldown: Duration,
    ) {
        let enabled = enabled && engine.is_some();
        let mut slot = self.trigger.lock().unwrap();
        let running = slot.take();
        // Same restart-on-mismatch rule as the reaper's verdict wiring:
        // `dry_run` is a construction-time parameter, so flipping D10's
        // switch on a live task has to go through a fresh one or it would
        // silently keep dispatching for real.
        if enabled
            && running.is_some()
            && self.trigger_dry_run_armed.load(Ordering::SeqCst) == dry_run
        {
            *slot = running;
            return;
        }
        if let Some(existing) = running {
            // Cancel first — checked immediately before the one call that
            // spawns an agent — then abort, keeping the handle so the next
            // switch-on waits for this one to be gone.
            *self.trigger_verdicts.lock().unwrap() = None;
            existing.cancel.store(true, Ordering::SeqCst);
            existing.handle.abort();
            *self.trigger_stopping.lock().unwrap() = Some(existing.handle);
        }
        if !enabled {
            *self.trigger_verdicts.lock().unwrap() = None;
            return;
        }
        let Some(engine) = engine else { return };
        let previous = self.trigger_stopping.lock().unwrap().take();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (verdicts_tx, verdicts_rx) = tokio::sync::mpsc::unbounded_channel();
        *self.trigger_verdicts.lock().unwrap() = Some(verdicts_tx);
        let task = trigger::Trigger::with_cancel_flag(
            control,
            engine,
            interval,
            cooldown,
            dry_run,
            cancelled.clone(),
        );
        let ticks = self.trigger_ticks.clone();
        let handle = tokio::spawn(async move {
            if let Some(prev) = previous {
                let _ = prev.await;
            }
            task.run(ticks, Some(verdicts_rx)).await;
        });
        self.trigger_dry_run_armed.store(dry_run, Ordering::SeqCst);
        *slot = Some(CancellableTask {
            handle,
            cancel: cancelled,
        });
    }

    fn reconcile_supervisor(&self, enabled: bool, control: Arc<dyn herdr::Herdr>) {
        self.reconcile_supervisor_with_intervals(
            enabled,
            control,
            Duration::from_secs(5),
            Duration::from_secs(3),
        );
    }

    /// `interval`/`backoff` are parameterized only so a test can drive the
    /// loop fast enough to observe real ticks without taking multiple
    /// seconds; every production call goes through
    /// [`reconcile_supervisor`](Self::reconcile_supervisor)'s fixed values.
    fn reconcile_supervisor_with_intervals(
        &self,
        enabled: bool,
        control: Arc<dyn herdr::Herdr>,
        interval: Duration,
        backoff: Duration,
    ) {
        let mut slot = self.supervisor.lock().unwrap();
        match (enabled, slot.take()) {
            (true, Some(existing)) => *slot = Some(existing), // already running
            (true, None) => {
                // Wait for whatever the previous "off" was stopping before
                // this task's loop does anything observable (pings,
                // spawns) — the sync `reconcile` call itself never blocks;
                // the wait happens inside the new task.
                let previous = self.supervisor_stopping.lock().unwrap().take();
                let cancelled = Arc::new(AtomicBool::new(false));
                let sup = supervisor::Supervisor::with_cancel_flag(
                    control,
                    Arc::new(supervisor::SpawnHerdr {
                        binary: supervisor::herdr_binary_from_env(),
                        // waggledance has no multi-session concept of its own
                        // today (only `default_socket_path()` is ever
                        // resolved) — "default" is the session
                        // `resolve_socket_path` treats identically to the
                        // legacy single-socket path this whole feature
                        // already talks to.
                        session: "default".to_string(),
                    }),
                    interval,
                    backoff,
                    cancelled.clone(),
                );
                let ticks = self.supervisor_ticks.clone();
                let handle = tokio::spawn(async move {
                    if let Some(prev) = previous {
                        let _ = prev.await;
                    }
                    sup.run(
                        ticks,
                        |health| {
                            tracing::info!(?health, "herdr health transition");
                        },
                        |step, wait| {
                            tracing::warn!(
                                step,
                                ?wait,
                                "herdr still unavailable; backing off before the next restart"
                            );
                        },
                    )
                    .await;
                });
                *slot = Some(CancellableTask {
                    handle,
                    cancel: cancelled,
                });
            }
            (false, Some(existing)) => {
                // Cancel immediately — checked by `Supervisor::check_once`
                // right before its next spawn — then abort the task, but
                // keep its handle so the next switch-on can wait for it to
                // actually be gone rather than racing it.
                existing.cancel.store(true, Ordering::SeqCst);
                existing.handle.abort();
                *self.supervisor_stopping.lock().unwrap() = Some(existing.handle);
            }
            (false, None) => {}
        }
    }

    fn reconcile_notify(
        &self,
        enabled: bool,
        control: Arc<dyn herdr::Herdr>,
        store: Arc<waggledance_core::notify_store::NotifyStore>,
        telegram: Option<(String, String)>,
        engine: Option<Arc<waggledance_core::Engine>>,
    ) {
        self.reconcile_notify_with_interval(
            enabled,
            control,
            store,
            telegram,
            engine,
            Duration::from_millis(2000),
        );
    }

    /// `interval` is parameterized for the same reason as
    /// [`reconcile_supervisor_with_intervals`](Self::reconcile_supervisor_with_intervals).
    fn reconcile_notify_with_interval(
        &self,
        enabled: bool,
        control: Arc<dyn herdr::Herdr>,
        store: Arc<waggledance_core::notify_store::NotifyStore>,
        telegram: Option<(String, String)>,
        engine: Option<Arc<waggledance_core::Engine>>,
        interval: Duration,
    ) {
        let mut slot = self.notify.lock().unwrap();
        match (enabled, slot.take()) {
            (true, Some(existing)) => {
                *slot = Some(existing);
                *self.notify_store.lock().unwrap() = Some(store);
            }
            (true, None) => {
                *self.notify_store.lock().unwrap() = Some(store.clone());
                let previous = self.notify_stopping.lock().unwrap().take();
                let notifier = notifier_for(telegram);
                // The engine is both the run-ownership oracle and the
                // registry of project roots bee activity is read from (A5)
                // -- no new plumbing, and the roots are re-asked each tick
                // so a project registered mid-run is picked up.
                let bee_roots: Option<Arc<dyn watcher::BeeRoots>> = engine.clone().map(|eng| {
                    let source: Arc<dyn watcher::BeeRoots> =
                        Arc::new(move || -> Vec<std::path::PathBuf> {
                            eng.list_projects()
                                .map(|ps| ps.into_iter().map(|p| p.root_path).collect())
                                .unwrap_or_default()
                        });
                    source
                });
                let service = match engine {
                    Some(eng) => {
                        let ownership: Arc<dyn notify::RunOwnership> =
                            Arc::new(move |pane_id: &str| -> bool {
                                is_pane_owned_by_run(&eng, pane_id)
                            });
                        Arc::new(notify::NotifyService::with_ownership(
                            store, notifier, ownership,
                        ))
                    }
                    None => Arc::new(notify::NotifyService::new(store, notifier)),
                };
                let mut poll_watcher = watcher::PollWatcher::new(control, interval);
                if let Some(roots) = bee_roots {
                    poll_watcher = poll_watcher.with_bee_roots(roots);
                }
                let ticks = self.notify_ticks.clone();
                *slot = Some(tokio::spawn(async move {
                    if let Some(prev) = previous {
                        let _ = prev.await;
                    }
                    poll_watcher
                        .run_async(ticks, move |event| {
                            let service = service.clone();
                            async move {
                                // Both cursors land here, on the same tick:
                                // herdr's screen-derived status and bee's
                                // own agent activity (A5).
                                let enqueued = match &event {
                                    watcher::WatchEvent::Status(change) => {
                                        tracing::info!(
                                            pane = %change.pane_id,
                                            status = change.status.as_str(),
                                            "agent status change"
                                        );
                                        service.record(change).await
                                    }
                                    watcher::WatchEvent::Activity(transition) => {
                                        tracing::info!(
                                            session = %transition.session_id,
                                            pane = transition.pane.as_deref().unwrap_or("-"),
                                            state = transition.to.word(),
                                            "bee agent activity change"
                                        );
                                        service
                                            .record_activity(
                                                &transition.session_id,
                                                transition.pane.as_deref(),
                                                &transition.to,
                                            )
                                            .await
                                    }
                                };
                                if enqueued {
                                    service.drain().await;
                                }
                            }
                        })
                        .await;
                }));
            }
            (false, Some(handle)) => {
                *self.notify_store.lock().unwrap() = None;
                handle.abort();
                *self.notify_stopping.lock().unwrap() = Some(handle);
            }
            (false, None) => {
                *self.notify_store.lock().unwrap() = None;
            }
        }
    }
}

/// Query the engine for whether a pane is currently owned by an active run (D3).
/// A pane owns a run when the latest run for that pane has not reached a terminal
/// state that the human already saw (i.e. status is "working", "pending", "blocked",
/// or "timeout", rather than terminal "done" or "failed").
fn is_pane_owned_by_run(engine: &waggledance_core::Engine, pane_id: &str) -> bool {
    let Ok(projects) = engine.list_projects() else {
        return false;
    };
    let mut latest_run: Option<waggledance_core::domain::Run> = None;
    for project in projects {
        if let Ok(runs) = engine.list_runs(&project.id, 50) {
            for run in runs {
                if run.pane_id == pane_id {
                    match &latest_run {
                        Some(current) if current.created_at >= run.created_at => {}
                        _ => latest_run = Some(run),
                    }
                }
            }
        }
    }
    match latest_run {
        Some(run) => matches!(
            run.status.as_str(),
            "working" | "pending" | "blocked" | "timeout"
        ),
        None => false,
    }
}

fn notifier_for(telegram: Option<(String, String)>) -> Arc<dyn notify::Notifier> {
    match telegram {
        Some((token, chat_id)) => match notify::TelegramNotifier::new(Some(token), Some(chat_id)) {
            Some(t) => Arc::new(t),
            None => Arc::new(notify::NullNotifier),
        },
        None => Arc::new(notify::NullNotifier),
    }
}

impl Drop for TerminalBackground {
    /// Belt-and-suspenders: a live task's runtime is already torn down with
    /// the process (or, in tests, with the single-test `#[tokio::test]`
    /// runtime) — this just makes cancellation immediate rather than
    /// implicit, and keeps a `TerminalBackground` dropped mid-test from
    /// leaving a supervisor loop's next `sleep` tick pending.
    fn drop(&mut self) {
        if let Some(t) = self.supervisor.lock().unwrap().take() {
            t.cancel.store(true, Ordering::SeqCst);
            t.handle.abort();
        }
        if let Some(h) = self.notify.lock().unwrap().take() {
            h.abort();
        }
        if let Some(h) = self.intake.lock().unwrap().take() {
            h.abort();
        }
        if let Some(h) = self.upkeep.lock().unwrap().take() {
            h.abort();
        }
        if let Some(h) = self.daily_upkeep.lock().unwrap().take() {
            h.abort();
        }
        if let Some(t) = self.reaper.lock().unwrap().take() {
            t.cancel.store(true, Ordering::SeqCst);
            t.handle.abort();
        }
        if let Some(t) = self.trigger.lock().unwrap().take() {
            t.cancel.store(true, Ordering::SeqCst);
            t.handle.abort();
        }
        if let Some(h) = self.trigger_stopping.lock().unwrap().take() {
            h.abort();
        }
        *self.trigger_verdicts.lock().unwrap() = None;
        if let Some(h) = self.supervisor_stopping.lock().unwrap().take() {
            h.abort();
        }
        if let Some(h) = self.notify_stopping.lock().unwrap().take() {
            h.abort();
        }
        if let Some(h) = self.reaper_stopping.lock().unwrap().take() {
            h.abort();
        }
        *self.notify_store.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod terminal_background_tests {
    //! D7 boundary, proved behaviorally now that `TerminalBackground` makes
    //! the constructions this module used to forbid by source-scanning
    //! `main.rs` (see the type's own doc comment for why that test shape no
    //! longer applies). Every test here uses `FakeHerdr` (default: up) and
    //! an in-memory `NotifyStore`, so nothing here ever spawns a real
    //! process or reaches the network — a live-down `FakeHerdr` is never
    //! configured, so `check_once`'s restart branch (which really would
    //! spawn `herdr`) never fires.
    use super::*;
    use crate::herdr::fake::FakeHerdr;
    use waggledance_core::config::TerminalConfig;
    use waggledance_core::notify_store::NotifyStore;

    fn store() -> Arc<NotifyStore> {
        Arc::new(NotifyStore::open_in_memory().unwrap())
    }

    /// The single most important D7 proof: a default (never-configured)
    /// `TerminalConfig` — both switches off — reconciled against a live
    /// `TerminalBackground` starts neither task. Removing either `(true,
    /// None) => { … tokio::spawn …}` arm entirely would not turn this test
    /// red (this cfg never reaches that arm) — it is
    /// `switch_on_starts_the_task_switch_off_stops_it` below that catches
    /// that half; this test instead catches a bug where the `(false, _)`
    /// arms accidentally spawn regardless of `enabled`.
    #[tokio::test]
    async fn default_config_starts_nothing() {
        let bg = TerminalBackground::new();
        bg.reconcile(
            &TerminalConfig::default(),
            Arc::new(FakeHerdr::new()),
            store(),
            None,
            None,
        );
        assert!(!bg.supervisor_running());
        assert!(!bg.notify_running());
        assert!(
            bg.notify_store().is_none(),
            "default config leaves dispatch store None"
        );
    }

    /// The supervisor switch: on starts the watchdog, off stops it — with no
    /// restart in between, both changes going through the same
    /// `TerminalBackground`. This is this manager's own bookkeeping
    /// (`slot.take()` empties the slot unconditionally as part of the
    /// match, before either arm's body runs) — it proves the switch is
    /// tracked correctly, but a cancellation that silently did nothing
    /// would leave this test green too (agent-terminal-21's finding, and
    /// the reason `docs/history/learnings/20260805-toothless-security-assertions.md`
    /// applies here). `supervisor_off_actually_stops_the_watchdog` below is
    /// the test with teeth: it observes a real side effect of the task
    /// having stopped, not just this bookkeeping.
    #[tokio::test]
    async fn supervisor_switch_on_starts_the_watchdog_off_stops_it() {
        let bg = TerminalBackground::new();
        let mut cfg = TerminalConfig {
            supervisor_enabled: true,
            ..Default::default()
        };

        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), store(), None, None);
        assert!(
            bg.supervisor_running(),
            "switching on must start the watchdog"
        );
        assert!(!bg.notify_running(), "the notify switch is still off");

        cfg.supervisor_enabled = false;
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), store(), None, None);
        assert!(
            !bg.supervisor_running(),
            "switching off must stop the watchdog"
        );
    }

    /// The notify switch: on starts the watcher/drain task, off stops it —
    /// same bookkeeping-only shape (and the same caveat) as the supervisor
    /// test above; `notify_off_actually_stops_the_watcher` below is the
    /// test with teeth.
    #[tokio::test]
    async fn notify_switch_on_starts_the_watcher_off_stops_it() {
        let bg = TerminalBackground::new();
        let mut cfg = TerminalConfig {
            notify_enabled: true,
            ..Default::default()
        };

        let st = store();
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), st.clone(), None, None);
        assert!(bg.notify_running(), "switching on must start the watcher");
        assert!(
            !bg.supervisor_running(),
            "the supervisor switch is still off"
        );
        assert!(
            bg.notify_store().is_some(),
            "switching on must hand the store down the dispatch path"
        );

        cfg.notify_enabled = false;
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), st, None, None);
        assert!(!bg.notify_running(), "switching off must stop the watcher");
        assert!(
            bg.notify_store().is_none(),
            "switching off must clear the dispatch path's store"
        );
    }

    /// Flipping one switch never disturbs the other — each `reconcile_*`
    /// call only ever touches its own slot.
    #[tokio::test]
    async fn switches_are_independent() {
        let bg = TerminalBackground::new();
        let mut cfg = TerminalConfig {
            supervisor_enabled: true,
            notify_enabled: true,
            ..Default::default()
        };
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), store(), None, None);
        assert!(bg.supervisor_running());
        assert!(bg.notify_running());

        cfg.notify_enabled = false;
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), store(), None, None);
        assert!(
            bg.supervisor_running(),
            "turning off notify must not touch the supervisor"
        );
        assert!(!bg.notify_running());
    }

    /// Reconciling twice with the same "on" config must not re-spawn (no
    /// observable effect here beyond not panicking/leaking — the `(true,
    /// Some(existing)) => *slot = Some(existing)` arm is what this exercises).
    #[tokio::test]
    async fn reconciling_an_already_running_switch_is_a_no_op() {
        let bg = TerminalBackground::new();
        let cfg = TerminalConfig {
            supervisor_enabled: true,
            notify_enabled: true,
            ..Default::default()
        };
        let st = store();
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), st.clone(), None, None);
        assert!(bg.supervisor_running());
        assert!(bg.notify_running());
        assert!(bg.notify_store().is_some());
        bg.reconcile(&cfg, Arc::new(FakeHerdr::new()), st, None, None);
        assert!(bg.supervisor_running());
        assert!(bg.notify_running());
        assert!(bg.notify_store().is_some());
    }

    /// D6 / dbn-3: reconcile is the single place the notify store is handed down
    /// to the dispatch path. With notifications enabled, the exact store
    /// instance is handed down; with notifications disabled, nothing is handed
    /// down (`None`) and no alerts are driven or sent.
    #[tokio::test]
    async fn reconcile_notify_switch_arms_and_disarms_dispatch_store() {
        let bg = TerminalBackground::new();
        let st = store();
        let fake = Arc::new(FakeHerdr::new());

        // Switch on -> dispatch path receives the exact store instance
        let on_cfg = TerminalConfig {
            notify_enabled: true,
            ..Default::default()
        };
        bg.reconcile(&on_cfg, fake.clone(), st.clone(), None, None);
        let handed_store = bg
            .notify_store()
            .expect("store must be present when notify switch is on");
        assert!(
            Arc::ptr_eq(&handed_store, &st),
            "the dispatch path must receive the same notification store instance the drain reads"
        );

        // Switch off -> dispatch path receives None
        let off_cfg = TerminalConfig {
            notify_enabled: false,
            ..Default::default()
        };
        bg.reconcile(&off_cfg, fake.clone(), st.clone(), None, None);
        assert!(
            bg.notify_store().is_none(),
            "D6: turning notify switch off must disarm the dispatch store"
        );
    }

    /// D6 / dbn-3 end-to-end reconcile: with notifications enabled, a dispatched
    /// run's alert in the store is delivered through the channel when drained;
    /// with notifications disabled, nothing is handed down, nothing is driven,
    /// and nothing is sent.
    #[tokio::test]
    async fn reconcile_with_notify_enabled_delivers_run_alerts_and_off_sends_nothing() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let st = store();
        let fast = Duration::from_millis(15);

        // 1. Notifications disabled: nothing is handed down and nothing is driven
        let off_cfg = TerminalConfig {
            notify_enabled: false,
            ..Default::default()
        };
        bg.reconcile(&off_cfg, fake.clone(), st.clone(), None, None);
        assert!(!bg.notify_running());
        assert!(bg.notify_store().is_none());

        // 2. Notifications enabled: store is handed down to dispatch path
        bg.reconcile_notify_with_interval(true, fake.clone(), st.clone(), None, None, fast);
        assert!(bg.notify_running());
        let dispatch_store = bg.notify_store().expect("switch on hands store down");

        // Enqueue a run-aware alert via the handed-down store (as orchestrate::finish does on Blocked)
        let enqueued = dispatch_store.enqueue_run_notification(
            "run-rec-1",
            "proj-alpha",
            "w1:p1",
            "blocked",
            "proj-alpha w1:p1 run-rec-1",
        );
        assert!(enqueued.is_ok());
        assert_eq!(st.undelivered().unwrap().len(), 1);

        // Drain the store via the NotifyService adapter (the same service created in reconcile)
        let notifier = Arc::new(notify::NullNotifier);
        let service = notify::NotifyService::new(st.clone(), notifier);
        let delivered = service.drain().await;
        assert_eq!(delivered, 1, "dispatched run alert must be delivered");
        assert_eq!(st.undelivered().unwrap().len(), 0);

        // 3. Notifications turned off: store is disarmed and nothing further is driven
        bg.reconcile_notify_with_interval(false, fake.clone(), st.clone(), None, None, fast);
        assert!(!bg.notify_running());
        assert!(bg.notify_store().is_none());
    }

    /// D3 / dbn-5: when a pane has an active dispatched run, the watcher's pane
    /// alert is suppressed because the run-aware alert owns that event.
    #[tokio::test]
    async fn reconcile_with_engine_suppresses_watcher_alert_for_owned_pane() {
        let engine = waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            waggledance_core::Config::default(),
        );
        let project = waggledance_core::domain::Project {
            id: "proj-1".into(),
            name: "test-proj".into(),
            root_path: std::path::PathBuf::from("/tmp/test"),
            created_at: waggledance_core::engine::now_rfc3339(),
            last_seen_at: waggledance_core::engine::now_rfc3339(),
            orchestration_enabled: true,
        };
        engine.store.upsert_project(&project).unwrap();
        let now = waggledance_core::engine::now_rfc3339();

        // 1. Working run owns the pane -> is_pane_owned_by_run is true
        let run = waggledance_core::domain::Run {
            id: "run-own-1".into(),
            project_id: project.id.clone(),
            pane_id: "w2:p4".into(),
            preset_label: None,
            task: "test task".into(),
            baseline: "".into(),
            marker: "".into(),
            status: "working".into(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        engine.insert_run(&run, None).unwrap();
        assert!(is_pane_owned_by_run(&engine, "w2:p4"));
        assert!(!is_pane_owned_by_run(&engine, "w1:p1"));

        // 2. Blocked run still owns the pane (suppressed in favour of run-aware alert)
        engine
            .update_run_status("run-own-1", "blocked", &now, None, None, "test", None)
            .unwrap();
        assert!(is_pane_owned_by_run(&engine, "w2:p4"));

        // 3. Done run has reached terminal state -> no longer owns the pane
        engine
            .update_run_status("run-own-1", "done", &now, None, None, "test", None)
            .unwrap();
        assert!(!is_pane_owned_by_run(&engine, "w2:p4"));
    }

    /// `main.rs` must still declare the modules this manager depends on —
    /// carried over from the previous guard so a future accidental removal
    /// of a `mod` line is still caught, even though the rest of that guard
    /// no longer applies (see the module doc comment).
    #[test]
    fn main_declares_the_background_modules() {
        let src = include_str!("main.rs");
        for m in [
            "mod notify;",
            "mod watcher;",
            "mod supervisor;",
            "mod reaper;",
        ] {
            assert!(src.contains(m), "main.rs must declare `{m}`");
        }
    }

    fn engine() -> Arc<waggledance_core::Engine> {
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = Some(false);
        Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ))
    }

    /// board-run-reaper: the sweep is mastered by BOTH the terminal family
    /// switch and its own `reaper_enabled` (which, unlike its two siblings,
    /// defaults on) — either one off runs no reaper at all.
    #[tokio::test]
    async fn reaper_runs_only_with_the_family_switch_and_its_own_switch_on() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());

        // Family off (the default), reaper switch on by default: nothing runs.
        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(engine()),
        );
        assert!(
            !bg.reaper_running(),
            "a terminal family switched off runs no reaper"
        );

        let mut cfg = TerminalConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(cfg.reaper_enabled, "the reaper's own switch defaults on");
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(
            bg.reaper_running(),
            "the terminal family on is enough to start the sweep"
        );

        cfg.reaper_enabled = false;
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(
            !bg.reaper_running(),
            "the narrow off-ramp must stop the sweep"
        );

        // And with no engine there is no ledger to sweep, switches or not.
        cfg.reaper_enabled = true;
        bg.reconcile(&cfg, fake, store(), None, None);
        assert!(!bg.reaper_running(), "no engine, no reaper");
    }

    #[tokio::test]
    async fn paseo_alone_runs_delivery_and_no_reaper() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = Some(true);
        let paseo_engine = Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ));

        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(paseo_engine),
        );
        assert!(bg.delivery_running(), "paseo on starts delivery");
        assert!(
            !bg.reaper_running(),
            "the reaper no longer sweeps paseo runs"
        );

        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(engine()),
        );
        assert!(!bg.delivery_running(), "paseo off stops delivery");
    }

    fn paseo_engine(enabled: Option<bool>) -> Arc<waggledance_core::Engine> {
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = enabled;
        config.openclaw.agent_id = "wd".into();
        Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ))
    }

    fn scripted_paseo(bg: &TerminalBackground, up: bool) -> (Arc<AtomicBool>, Arc<AtomicU64>) {
        let answers = Arc::new(AtomicBool::new(up));
        let probes = Arc::new(AtomicU64::new(0));
        let (a, p) = (answers.clone(), probes.clone());
        bg.set_paseo_probe(
            Arc::new(move |_| {
                p.fetch_add(1, Ordering::SeqCst);
                a.load(Ordering::SeqCst)
            }),
            Duration::from_millis(20),
        );
        (answers, probes)
    }

    async fn eventually(what: &str, check: impl Fn() -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !check() {
            assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn paseo_down_at_start_starts_delivery_and_heartbeat_once_it_answers_without_a_restart() {
        let bg = TerminalBackground::new();
        let (answers, probes) = scripted_paseo(&bg, false);
        bg.reconcile(
            &TerminalConfig::default(),
            Arc::new(FakeHerdr::new()),
            store(),
            None,
            Some(paseo_engine(None)),
        );
        eventually("the gate keeps probing", || {
            probes.load(Ordering::SeqCst) >= 3
        })
        .await;
        assert_eq!(bg.delivery_starts(), 0, "no delivery while Paseo is down");
        assert_eq!(bg.heartbeat_starts(), 0, "no heartbeat while Paseo is down");
        assert!(bg.paseo_gate_running());

        answers.store(true, Ordering::SeqCst);
        eventually("delivery and heartbeat start", || {
            bg.delivery_starts() == 1 && bg.heartbeat_starts() == 1
        })
        .await;
        assert!(bg.delivery_alive());
        assert!(bg.heartbeat_alive());
        eventually("the gate stops probing", || !bg.paseo_gate_running()).await;
        let settled = probes.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(probes.load(Ordering::SeqCst), settled, "no probes once up");
    }

    #[tokio::test]
    async fn a_paseo_outage_after_start_does_not_abort_running_delivery_or_heartbeat() {
        let bg = TerminalBackground::new();
        let (answers, _probes) = scripted_paseo(&bg, true);
        let engine = paseo_engine(None);
        let fake = Arc::new(FakeHerdr::new());
        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(engine.clone()),
        );
        eventually("delivery and heartbeat start", || {
            bg.delivery_starts() == 1 && bg.heartbeat_starts() == 1
        })
        .await;

        answers.store(false, Ordering::SeqCst);
        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(engine),
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(bg.delivery_alive(), "an outage must not abort delivery");
        assert!(
            bg.heartbeat_alive(),
            "an outage must not abort the heartbeat"
        );
        assert_eq!(bg.delivery_starts(), 1, "delivery is not restarted");
        assert_eq!(bg.heartbeat_starts(), 1, "the heartbeat is not restarted");
    }

    #[tokio::test]
    async fn paseo_enabled_false_starts_no_gate_and_never_probes() {
        let bg = TerminalBackground::new();
        let (_answers, probes) = scripted_paseo(&bg, true);
        bg.reconcile(
            &TerminalConfig::default(),
            Arc::new(FakeHerdr::new()),
            store(),
            None,
            Some(paseo_engine(Some(false))),
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(probes.load(Ordering::SeqCst), 0);
        assert!(!bg.paseo_gate_running());
        assert!(!bg.delivery_running());
        assert!(!bg.heartbeat_running());
        assert_eq!(bg.delivery_starts() + bg.heartbeat_starts(), 0);
    }

    #[tokio::test]
    async fn turning_paseo_off_stops_a_gate_that_is_still_waiting() {
        let bg = TerminalBackground::new();
        let (_answers, probes) = scripted_paseo(&bg, false);
        let fake = Arc::new(FakeHerdr::new());
        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(paseo_engine(None)),
        );
        eventually("the gate probes", || probes.load(Ordering::SeqCst) >= 1).await;
        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(paseo_engine(Some(false))),
        );
        assert!(!bg.delivery_running());
        assert!(!bg.heartbeat_running());
        tokio::time::sleep(Duration::from_millis(50)).await;
        let stopped = probes.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            probes.load(Ordering::SeqCst),
            stopped,
            "the gate stopped probing"
        );
    }

    #[tokio::test]
    async fn an_openclaw_agent_id_starts_the_wake_and_its_absence_stops_it() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = Some(false);
        config.openclaw.agent_id = "wd".into();
        let wd_engine = Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ));

        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(wd_engine),
        );
        assert!(bg.wake_running(), "an agent_id starts the wake");
        assert!(!bg.delivery_running(), "the wake does not need paseo");
        assert!(
            !bg.heartbeat_running(),
            "the heartbeat drives paseo, so it waits for it"
        );

        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(engine()),
        );
        assert!(!bg.wake_running(), "no agent_id stops the wake");
    }

    #[tokio::test]
    async fn reply_routes_or_pending_deliveries_start_the_reply_outbox() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = Some(false);
        config
            .reply_routes
            .push(waggledance_core::config::ReplyRouteConfig {
                id: "dot-a".into(),
                token_sha256: "0".repeat(64),
                command: vec!["/bin/true".into()],
            });
        let routed_engine = Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ));

        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(routed_engine),
        );
        assert!(
            bg.reply_running(),
            "registered reply route starts the outbox"
        );

        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(engine()),
        );
        assert!(
            !bg.reply_running(),
            "no reply routes and no pending deliveries stops the outbox"
        );
    }

    #[tokio::test]
    async fn an_agent_id_with_paseo_starts_the_heartbeat_and_its_absence_stops_it() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let mut config = waggledance_core::Config::default();
        config.paseo.enabled = Some(true);
        config.openclaw.agent_id = "wd".into();
        let wd_engine = Arc::new(waggledance_core::Engine::new(
            waggledance_core::SqliteStore::open_in_memory().unwrap(),
            config,
        ));

        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(wd_engine),
        );
        assert!(
            bg.heartbeat_running(),
            "agent_id and paseo start the heartbeat"
        );

        bg.reconcile(
            &TerminalConfig::default(),
            fake,
            store(),
            None,
            Some(engine()),
        );
        assert!(!bg.heartbeat_running(), "no agent_id stops the heartbeat");
    }

    #[tokio::test]
    async fn the_intake_loop_runs_when_enabled_with_an_email_and_stops_when_disabled() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let with = |enabled: bool, email: &str| {
            let mut config = waggledance_core::Config::default();
            config.paseo.enabled = Some(false);
            config.intake.enabled = enabled;
            config.intake.user_email = email.into();
            Arc::new(waggledance_core::Engine::new(
                waggledance_core::SqliteStore::open_in_memory().unwrap(),
                config,
            ))
        };
        let reconcile = |e| {
            bg.reconcile(
                &TerminalConfig::default(),
                fake.clone(),
                store(),
                None,
                Some(e),
            )
        };
        reconcile(with(true, ""));
        assert!(!bg.intake_running(), "no email keeps the intake loop off");
        reconcile(with(false, "me@example.test"));
        assert!(!bg.intake_running(), "disabled keeps the intake loop off");
        reconcile(with(true, "me@example.test"));
        assert!(bg.intake_running(), "enabled with an email starts the loop");
        reconcile(with(false, "me@example.test"));
        assert!(!bg.intake_running(), "enabled = false stops the loop");
    }

    #[tokio::test]
    async fn the_upkeep_loop_runs_with_an_upkeep_section_and_stops_when_it_is_removed() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let with = |upkeep: Option<u64>| {
            let mut config = waggledance_core::Config::default();
            config.paseo.enabled = Some(false);
            config.upkeep = upkeep.map(|interval_minutes| waggledance_core::config::UpkeepConfig {
                interval_minutes,
                ..Default::default()
            });
            Arc::new(waggledance_core::Engine::new(
                waggledance_core::SqliteStore::open_in_memory().unwrap(),
                config,
            ))
        };
        let reconcile = |e| {
            bg.reconcile(
                &TerminalConfig::default(),
                fake.clone(),
                store(),
                None,
                Some(e),
            )
        };
        reconcile(with(None));
        assert!(!bg.upkeep_running(), "no section keeps the loop off");
        reconcile(with(Some(0)));
        assert!(!bg.upkeep_running(), "interval 0 keeps the loop off");
        reconcile(with(Some(60)));
        assert!(bg.upkeep_running(), "a section starts the loop");
        reconcile(with(None));
        assert!(!bg.upkeep_running(), "removing the section stops the loop");
    }

    #[tokio::test]
    async fn the_daily_upkeep_loop_runs_only_when_daily_at_parses() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());
        let with = |daily_at: Option<&str>| {
            let mut config = waggledance_core::Config::default();
            config.paseo.enabled = Some(false);
            config.upkeep = Some(waggledance_core::config::UpkeepConfig {
                interval_minutes: 0,
                daily_at: daily_at.map(str::to_string),
                daily_utc_offset: Some("+07:00".into()),
            });
            Arc::new(waggledance_core::Engine::new(
                waggledance_core::SqliteStore::open_in_memory().unwrap(),
                config,
            ))
        };
        let reconcile = |e| {
            bg.reconcile(
                &TerminalConfig::default(),
                fake.clone(),
                store(),
                None,
                Some(e),
            )
        };
        reconcile(with(None));
        assert!(!bg.daily_upkeep_running(), "no daily_at keeps it off");
        reconcile(with(Some("soon")));
        assert!(
            !bg.daily_upkeep_running(),
            "an invalid daily_at keeps it off"
        );
        reconcile(with(Some("01:00")));
        assert!(bg.daily_upkeep_running(), "a valid daily_at starts it");
        assert!(!bg.upkeep_running(), "the hourly loop stays off");
        reconcile(with(None));
        assert!(!bg.daily_upkeep_running(), "removing daily_at stops it");
    }

    /// The reaper's own teeth: `reaper_ticks` counts completed sweeps, so a
    /// switch-off that only emptied the slot would leave this advancing.
    #[tokio::test]
    async fn reaper_off_actually_stops_the_sweep() {
        let bg = TerminalBackground::new();
        let fake: Arc<dyn crate::herdr::Herdr> = Arc::new(FakeHerdr::new());
        let fast = Duration::from_millis(15);

        bg.reconcile_reaper_with_timings(true, fake.clone(), Some(engine()), fast, fast);
        tokio::time::sleep(Duration::from_millis(90)).await;
        let ticks_while_on = bg.reaper_ticks();
        assert!(
            ticks_while_on >= 2,
            "the reaper must actually sweep while switched on (ticks={ticks_while_on})"
        );

        bg.reconcile_reaper_with_timings(false, fake, Some(engine()), fast, fast);
        let ticks_at_off = bg.reaper_ticks();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            ticks_at_off,
            bg.reaper_ticks(),
            "switching off must stop the sweep from ticking again"
        );
    }

    /// observer-tick-trigger D6: the trigger is off in a default config, and
    /// mastered by BOTH the terminal family switch and its own — the
    /// off-by-default class, unlike the reaper beside it.
    #[tokio::test]
    async fn trigger_runs_only_with_the_family_switch_and_its_own_switch_on() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());

        assert!(
            !TerminalConfig::default().trigger_enabled,
            "a task that spawns an LLM agent must never default on"
        );
        bg.reconcile(
            &TerminalConfig::default(),
            fake.clone(),
            store(),
            None,
            Some(engine()),
        );
        assert!(!bg.trigger_running(), "default config starts no trigger");

        // Its own switch on, family off: still nothing.
        let mut cfg = TerminalConfig {
            trigger_enabled: true,
            ..Default::default()
        };
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(
            !bg.trigger_running(),
            "the family switch masters this one too"
        );

        cfg.enabled = true;
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(bg.trigger_running(), "both switches on starts the trigger");

        // And with no engine there is no ledger, registry, or consent bit to
        // read — switches or not.
        bg.reconcile(&cfg, fake, store(), None, None);
        assert!(!bg.trigger_running(), "no engine, no trigger");
    }

    /// The trigger's own teeth, mirroring `reaper_off_actually_stops_the_sweep`
    /// exactly: `trigger_ticks` counts completed polls, so a switch-off that
    /// only emptied the slot would leave this advancing.
    #[tokio::test]
    async fn trigger_off_actually_stops_the_loop() {
        let bg = TerminalBackground::new();
        let fake: Arc<dyn crate::herdr::Herdr> = Arc::new(FakeHerdr::new());
        let fast = Duration::from_millis(15);

        assert_eq!(bg.trigger_ticks(), 0, "nothing ticks before the switch-on");
        bg.reconcile_trigger_with_timings(true, false, fake.clone(), Some(engine()), fast, fast);
        tokio::time::sleep(Duration::from_millis(90)).await;
        let ticks_while_on = bg.trigger_ticks();
        assert!(
            ticks_while_on >= 2,
            "the trigger must actually poll while switched on (ticks={ticks_while_on})"
        );

        bg.reconcile_trigger_with_timings(false, false, fake, Some(engine()), fast, fast);
        let ticks_at_off = bg.trigger_ticks();
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(
            ticks_at_off,
            bg.trigger_ticks(),
            "switching off must stop the trigger from polling again"
        );
    }

    /// The D4a wiring, at the seam `reconcile` owns: the reaper is handed
    /// the trigger's verdict inbox exactly when the trigger is armed, and
    /// nothing otherwise — including when the trigger is armed AFTER the
    /// reaper was already sweeping, which only a restart can deliver.
    #[tokio::test]
    async fn the_reaper_carries_the_triggers_verdict_inbox_only_while_it_is_armed() {
        let bg = TerminalBackground::new();
        let fake = Arc::new(FakeHerdr::new());

        // Reaper alone (the default pair): no inbox exists at all.
        let mut cfg = TerminalConfig {
            enabled: true,
            ..Default::default()
        };
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(bg.reaper_running());
        assert!(
            bg.trigger_verdicts.lock().unwrap().is_none(),
            "a trigger-off install costs the reaper nothing"
        );

        // Arming the trigger while the reaper is already sweeping must reach
        // the reaper, which means restarting it.
        cfg.trigger_enabled = true;
        bg.reconcile(&cfg, fake.clone(), store(), None, Some(engine()));
        assert!(bg.trigger_running());
        assert!(
            bg.trigger_verdicts.lock().unwrap().is_some(),
            "the inbox is armed with the trigger"
        );
        assert!(
            bg.reaper_verdicts_armed.load(Ordering::SeqCst),
            "the running sweep must have been rebuilt around the new inbox"
        );

        // Disarming clears it again, both halves.
        cfg.trigger_enabled = false;
        bg.reconcile(&cfg, fake, store(), None, Some(engine()));
        assert!(!bg.trigger_running());
        assert!(bg.trigger_verdicts.lock().unwrap().is_none());
        assert!(
            !bg.reaper_verdicts_armed.load(Ordering::SeqCst),
            "and the sweep goes back to dropping its verdicts"
        );
    }

    /// Defect (1), the test with teeth: `supervisor_ticks` is a real side
    /// effect of the watchdog loop still running, not this manager's own
    /// bookkeeping. Manually verified red/green: replacing
    /// `existing.handle.abort()` in `reconcile_supervisor_with_intervals`'s
    /// `(false, Some(existing))` arm with a no-op turns this red (ticks
    /// keep advancing after "off") while leaving
    /// `supervisor_switch_on_starts_the_watchdog_off_stops_it` above green.
    #[tokio::test]
    async fn supervisor_off_actually_stops_the_watchdog() {
        let bg = TerminalBackground::new();
        let fake: Arc<dyn crate::herdr::Herdr> = Arc::new(FakeHerdr::new());
        let fast = Duration::from_millis(15);

        bg.reconcile_supervisor_with_intervals(true, fake.clone(), fast, fast);
        // Let the watchdog actually tick a few times before turning it off.
        tokio::time::sleep(Duration::from_millis(90)).await;
        let ticks_while_on = bg.supervisor_ticks();
        assert!(
            ticks_while_on >= 2,
            "the watchdog must actually run while switched on (ticks={ticks_while_on})"
        );

        bg.reconcile_supervisor_with_intervals(false, fake.clone(), fast, fast);
        let ticks_at_off = bg.supervisor_ticks();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let ticks_after_wait = bg.supervisor_ticks();
        assert_eq!(
            ticks_at_off, ticks_after_wait,
            "switching off must stop the watchdog from ticking again — \
             a no-op cancellation would let this keep advancing"
        );
    }

    /// Same proof, against the notify task's poll cycles.
    #[tokio::test]
    async fn notify_off_actually_stops_the_watcher() {
        let bg = TerminalBackground::new();
        let fake: Arc<dyn crate::herdr::Herdr> = Arc::new(FakeHerdr::new());
        let fast = Duration::from_millis(15);

        bg.reconcile_notify_with_interval(true, fake.clone(), store(), None, None, fast);
        tokio::time::sleep(Duration::from_millis(90)).await;
        let ticks_while_on = bg.notify_ticks();
        assert!(
            ticks_while_on >= 2,
            "the watcher must actually poll while switched on (ticks={ticks_while_on})"
        );

        bg.reconcile_notify_with_interval(false, fake.clone(), store(), None, None, fast);
        let ticks_at_off = bg.notify_ticks();
        tokio::time::sleep(Duration::from_millis(150)).await;
        let ticks_after_wait = bg.notify_ticks();
        assert_eq!(
            ticks_at_off, ticks_after_wait,
            "switching off must stop the watcher from polling again"
        );
    }

    /// A `Herdr` whose `ping` takes a while and counts how many calls are
    /// ever in flight at once — every other method is unreachable from the
    /// supervisor path and panics if that assumption ever breaks. Lets
    /// `switching_off_then_on_never_leaves_two_supervisors_pinging_at_once`
    /// observe overlap directly rather than inferring it from timing.
    struct SlowPingHerdr {
        in_flight: Arc<std::sync::atomic::AtomicUsize>,
        max_in_flight: Arc<std::sync::atomic::AtomicUsize>,
        delay: Duration,
    }

    /// Decrements `in_flight` on drop rather than after `sleep` returns —
    /// an aborted task's `ping()` future is dropped mid-`sleep` (cancellation
    /// never runs code *after* the await it lands on), so decrementing only
    /// on normal completion would leave a cancelled ping's slot stuck
    /// "in flight" forever and falsely report overlap that never happened.
    struct InFlightGuard(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for InFlightGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[async_trait::async_trait]
    impl crate::herdr::Herdr for SlowPingHerdr {
        async fn snapshot(&self) -> crate::herdr::Result<crate::herdr::Snapshot> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn ping(&self) -> crate::herdr::Result<crate::herdr::ProtocolInfo> {
            let now = self
                .in_flight
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                + 1;
            self.max_in_flight
                .fetch_max(now, std::sync::atomic::Ordering::SeqCst);
            let _guard = InFlightGuard(self.in_flight.clone());
            tokio::time::sleep(self.delay).await;
            Ok(crate::herdr::ProtocolInfo {
                protocol: crate::herdr::HERDR_PROTOCOL,
                server_version: "slow-fake".into(),
            })
        }
        async fn read_pane(
            &self,
            _pane_id: &str,
            _source: crate::herdr::ReadSource,
            _lines: usize,
        ) -> crate::herdr::Result<crate::herdr::ScreenRead> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn send_input(
            &self,
            _pane_id: &str,
            _text: &str,
            _submit: bool,
        ) -> crate::herdr::Result<()> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn agent_prompt(
            &self,
            _pane_id: &str,
            _text: &str,
            _until: &[crate::herdr::AgentStatus],
            _timeout_ms: u64,
        ) -> crate::herdr::Result<crate::herdr::AgentStatus> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn agent_wait(
            &self,
            _pane_id: &str,
            _until: &[crate::herdr::AgentStatus],
            _timeout_ms: u64,
        ) -> crate::herdr::Result<crate::herdr::AgentStatus> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn send_text(&self, _pane_id: &str, _bytes: &str) -> crate::herdr::Result<()> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn send_keys(&self, _pane_id: &str, _keys: &[String]) -> crate::herdr::Result<()> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn tab_create(
            &self,
            _workspace_id: &str,
            _cwd: Option<&str>,
        ) -> crate::herdr::Result<crate::herdr::TabCreated> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn agent_start(
            &self,
            _pane_id: &str,
            _argv: &[String],
        ) -> crate::herdr::Result<crate::herdr::AgentStarted> {
            unimplemented!("not exercised by the supervisor")
        }
        async fn close_pane(&self, _pane_id: &str) -> crate::herdr::Result<()> {
            unimplemented!("not exercised by the supervisor")
        }
    }

    /// Defect (5): a rapid off-then-on must never leave two supervisor
    /// generations able to ping (and, on a down herdr, spawn) at the same
    /// time — `reconcile_supervisor_with_intervals`'s new generation must
    /// wait for the previous one to actually be gone before it starts
    /// pinging at all.
    #[tokio::test]
    async fn switching_off_then_on_never_leaves_two_supervisors_pinging_at_once() {
        let bg = TerminalBackground::new();
        let in_flight = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let max_in_flight = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let herdr: Arc<dyn crate::herdr::Herdr> = Arc::new(SlowPingHerdr {
            in_flight: in_flight.clone(),
            max_in_flight: max_in_flight.clone(),
            delay: Duration::from_millis(40),
        });
        let fast = Duration::from_millis(5);

        bg.reconcile_supervisor_with_intervals(true, herdr.clone(), fast, fast);
        // Let a ping actually be in flight before the risky rapid sequence.
        tokio::time::sleep(Duration::from_millis(10)).await;
        bg.reconcile_supervisor_with_intervals(false, herdr.clone(), fast, fast);
        bg.reconcile_supervisor_with_intervals(true, herdr.clone(), fast, fast);
        // Give both generations time to attempt overlap if the guard were broken.
        tokio::time::sleep(Duration::from_millis(200)).await;

        assert_eq!(
            max_in_flight.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "at most one supervisor generation may ping herdr at a time, even across an off-then-on"
        );
    }
}

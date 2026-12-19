//! Watchdog and recovery for the main WebView window.
//!
//! On some Windows machines (for example when the app is started from a
//! restricted or sandboxed parent process) WebView2's GPU process can crash at
//! startup, leaving a live process with a completely blank window. This module
//! turns that silent failure into a recoverable one:
//!
//! 1. The frontend reports readiness after React mounts the app and keeps
//!    sending heartbeats. A missing handshake (or missed heartbeats confirmed by
//!    an active probe) means the WebView is dead.
//! 2. The main window is recreated once with GPU acceleration disabled.
//! 3. If that also fails, the bundled browser panel is started in-process on
//!    `127.0.0.1:3210`, opened in the system browser, and the tray stays
//!    available with "Open Browser Panel" / "Retry Window" / "Quit" actions.
//!
//! Every step is written to `~/.codex-locker/logs/webview-guard.log`.

use std::io::Write;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime, WebviewWindowBuilder};

pub const MAIN_WINDOW_LABEL: &str = "main";
pub const PANEL_HOST: &str = "127.0.0.1";
pub const PANEL_PORT_DEFAULT: u16 = 3210;
const PANEL_PORT_ATTEMPTS: u16 = 10;

/// How long the frontend gets to report readiness after a window is created.
pub const READY_TIMEOUT_MS: u64 = 20_000;
/// How often the frontend sends a heartbeat while running.
pub const HEARTBEAT_INTERVAL_MS: u64 = 3_000;
/// Silence after which the watchdog actively probes the WebView with `eval`.
pub const HEARTBEAT_MISS_MS: u64 = 12_000;
/// How long the probe may stay unanswered before the WebView is declared dead.
pub const PROBE_TIMEOUT_MS: u64 = 8_000;
/// How long a main window may exist in the manager while the runtime cannot
/// reach it (failed creation) before the attempt is declared failed.
pub const WINDOW_UNREACHABLE_TIMEOUT_MS: u64 = 2_000;

const WATCHDOG_TICK: Duration = Duration::from_millis(500);
const PROBE_SCRIPT: &str = "window.__codexLockerPing && window.__codexLockerPing();";

/// Browser arguments for the GPU-disabled retry attempt. wry replaces its
/// default arguments when `additional_browser_args` is set, so the Tauri/wry
/// defaults must be repeated here.
pub const GPU_DISABLED_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-gpu --disable-gpu-compositing";

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn now_ms() -> u64 {
    START.elapsed().as_millis() as u64
}

/// Result of evaluating the WebView health at a point in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthAction {
    /// The WebView is alive (or waiting within its grace period).
    Healthy,
    /// Not enough information yet; check again on the next tick.
    Wait,
    /// Heartbeats stopped; deliver the active probe script to the WebView.
    Probe,
    /// The WebView is considered dead and recovery should start.
    Fail,
}

/// Pure state machine behind the watchdog. Kept free of Tauri types so the
/// timing rules can be unit tested.
#[derive(Debug, Clone)]
pub struct HealthTracker {
    pub attempt: u64,
    ready_attempt: u64,
    attempt_started_ms: u64,
    last_seen_ms: u64,
    probe_sent_ms: Option<u64>,
    visible_since_ms: Option<u64>,
}

impl HealthTracker {
    pub fn new(attempt: u64, now_ms: u64) -> Self {
        Self {
            attempt,
            ready_attempt: 0,
            attempt_started_ms: now_ms,
            last_seen_ms: 0,
            probe_sent_ms: None,
            visible_since_ms: None,
        }
    }

    /// Begin monitoring a freshly created main window.
    pub fn start_attempt(&mut self, attempt: u64, now_ms: u64) {
        self.attempt = attempt;
        self.ready_attempt = 0;
        self.attempt_started_ms = now_ms;
        self.last_seen_ms = 0;
        self.probe_sent_ms = None;
        self.visible_since_ms = None;
    }

    /// The frontend of `attempt` started executing.
    pub fn on_ready(&mut self, attempt: u64, now_ms: u64) {
        if attempt != self.attempt || self.ready_attempt == attempt {
            return;
        }
        self.ready_attempt = attempt;
        self.last_seen_ms = now_ms;
        self.probe_sent_ms = None;
    }

    /// A heartbeat (or probe answer) arrived from the frontend.
    pub fn on_heartbeat(&mut self, now_ms: u64) {
        if self.ready_attempt != self.attempt {
            return;
        }
        self.last_seen_ms = now_ms;
        self.probe_sent_ms = None;
    }

    /// Evaluate health. `window_visible` should be false while the window is
    /// hidden or minimized so background timer throttling cannot cause a false
    /// positive.
    pub fn observe(&mut self, now_ms: u64, window_visible: bool) -> HealthAction {
        if !window_visible {
            if self.visible_since_ms.take().is_some() {
                // Pause checks while hidden; drop any pending probe.
                self.probe_sent_ms = None;
            }
            return HealthAction::Wait;
        }

        if self.visible_since_ms.is_none() {
            self.visible_since_ms = Some(now_ms);
            if self.ready_attempt == self.attempt {
                // Grace period after the window becomes visible again: the
                // page may have been throttled while hidden.
                self.last_seen_ms = now_ms;
                self.probe_sent_ms = None;
            }
        }

        if self.ready_attempt != self.attempt {
            if now_ms.saturating_sub(self.attempt_started_ms) >= READY_TIMEOUT_MS {
                return HealthAction::Fail;
            }
            return HealthAction::Wait;
        }

        if let Some(sent) = self.probe_sent_ms {
            if now_ms.saturating_sub(sent) >= PROBE_TIMEOUT_MS {
                return HealthAction::Fail;
            }
            return HealthAction::Wait;
        }

        if now_ms.saturating_sub(self.last_seen_ms) >= HEARTBEAT_MISS_MS {
            self.probe_sent_ms = Some(now_ms);
            return HealthAction::Probe;
        }

        HealthAction::Healthy
    }
}

struct GuardState {
    tracker: HealthTracker,
    degraded: bool,
    retry_attempted: bool,
    recovering: bool,
    panel_url: Option<String>,
    window_present: bool,
    /// Label of the window that currently acts as the main window. Starts as
    /// "main" and changes when a recovery window replaces it.
    main_label: String,
    /// Labels of older main windows that are hidden and should be destroyed
    /// once the replacement window reports healthy.
    stale_labels: Vec<String>,
    /// Earliest time the main window was missing or unreachable.
    window_error_since: Option<u64>,
}

static STATE: LazyLock<Mutex<GuardState>> = LazyLock::new(|| {
    Mutex::new(GuardState {
        tracker: HealthTracker::new(1, now_ms()),
        degraded: false,
        retry_attempted: false,
        recovering: false,
        panel_url: None,
        window_present: true,
        main_label: MAIN_WINDOW_LABEL.to_string(),
        stale_labels: Vec::new(),
        window_error_since: None,
    })
});

// Switch the monitored label and the attempt together, before the new
// WebView can send its first report. An older window may still be alive.
impl GuardState {
    fn start_replacement(&mut self, now: u64) -> (u64, String) {
        let attempt = self.tracker.attempt + 1;
        let old = std::mem::replace(&mut self.main_label, format!("main-recovery-{attempt}"));
        self.stale_labels.push(old.clone());
        self.tracker.start_attempt(attempt, now);
        self.recovering = true;
        self.window_error_since = None;
        (attempt, old)
    }
}

static PANEL_START_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn lock_state() -> MutexGuard<'static, GuardState> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Start the watchdog thread. Called once from the Tauri setup hook.
pub fn setup(app: &AppHandle) {
    if force_browser_panel_requested() {
        log_line(
            "CODEX_LOCKER_FORCE_BROWSER_PANEL is set; starting directly in browser panel mode",
        );
        enter_fallback(app);
        // Keep monitoring available for a later manual retry from the tray.
    }

    let handle = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("webview-guard".into())
        .spawn(move || watchdog_loop(handle))
    {
        eprintln!("[webview-guard] failed to start watchdog thread: {error}");
    }
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

/// Escape hatch for machines where WebView2 cannot run at all (missing or
/// broken runtime): launch straight into the browser panel.
pub fn force_browser_panel_requested() -> bool {
    env_flag("CODEX_LOCKER_FORCE_BROWSER_PANEL")
}

/// Test hook: makes the health handshake get ignored so the full recovery
/// pipeline (handshake timeout -> GPU-disabled retry -> browser panel) can be
/// exercised on a real machine.
pub fn simulated_failure_requested() -> bool {
    env_flag("CODEX_LOCKER_TEST_FORCE_WEBVIEW_FAILURE")
}

/// Test hook: ignore only the first attempt's handshake so the GPU-disabled
/// replacement window can be verified to recover into a healthy app.
pub fn fail_first_attempt_requested() -> bool {
    env_flag("CODEX_LOCKER_TEST_FAIL_FIRST_ATTEMPT")
}

/// Called when React has committed the main window.
pub fn report_ready(window_label: &str) {
    if simulated_failure_requested() {
        return;
    }
    let mut state = lock_state();
    if window_label != state.main_label {
        return;
    }
    if fail_first_attempt_requested() && state.tracker.attempt == 1 {
        return;
    }
    let attempt = state.tracker.attempt;
    state.tracker.on_ready(attempt, now_ms());
}

/// Periodic liveness signal from the main window's frontend.
pub fn heartbeat(window_label: &str) {
    if simulated_failure_requested() {
        return;
    }
    let mut state = lock_state();
    if state.main_label == window_label {
        state.tracker.on_heartbeat(now_ms());
    }
}

/// Whether the app fell back to the browser panel.
pub fn is_degraded() -> bool {
    lock_state().degraded
}

/// Label of the window that currently acts as the main window.
pub fn main_window_label() -> String {
    lock_state().main_label.clone()
}

/// Whether `label` belongs to the current main window (used by the window
/// event handler and the readiness handshake).
pub fn is_main_window_label(label: &str) -> bool {
    lock_state().main_label == label
}

/// Whether a request to exit because the last window was destroyed must be
/// ignored: either the main window is being recreated right now, or the app
/// lives in the browser-panel fallback and must keep its tray/panel alive.
pub fn should_prevent_exit() -> bool {
    let state = lock_state();
    state.recovering || state.degraded
}

fn debug_enabled() -> bool {
    env_flag("CODEX_LOCKER_WEBVIEW_GUARD_DEBUG")
}

struct GuardLogger;

impl log::Log for GuardLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            log_line(&format!(
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            ));
        }
    }

    fn flush(&self) {}
}

static LOGGER: GuardLogger = GuardLogger;

/// Install a minimal logger so warnings and errors from Tauri, wry and tao
/// (for example a failed window or WebView2 creation) end up in the guard log.
pub fn init_logger() {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Warn);
}

fn debug_log(message: &str) {
    if debug_enabled() {
        log_line(&format!("[debug] {message}"));
    }
}

fn watchdog_loop(app: AppHandle) {
    loop {
        std::thread::sleep(WATCHDOG_TICK);
        // Query the window before taking the state lock: window calls may
        // dispatch to the main thread, which also locks STATE in commands.
        let main_label = main_window_label();
        let window = app.get_webview_window(&main_label);
        let window_present = window.is_some();
        let mut window_error = None;
        let window_visible = match &window {
            Some(window) => match window.is_visible() {
                Ok(visible) => match window.is_minimized() {
                    Ok(minimized) => visible && !minimized,
                    Err(error) => {
                        window_error = Some(format!("is_minimized failed: {error}"));
                        false
                    }
                },
                Err(error) => {
                    window_error = Some(format!("is_visible failed: {error}"));
                    false
                }
            },
            None => false,
        };
        let now = now_ms();
        let (action, presence_log, debug_snapshot, stale_labels) = {
            let mut state = lock_state();
            if state.degraded || state.recovering || state.main_label != main_label {
                continue;
            }
            let presence_log = if state.window_present != window_present {
                state.window_present = window_present;
                Some(if window_present {
                    format!(
                        "main window is registered in the window manager again (attempt {})",
                        state.tracker.attempt
                    )
                } else {
                    format!(
                        "main window is missing from the window manager (attempt {})",
                        state.tracker.attempt
                    )
                })
            } else {
                None
            };
            let mut action = state.tracker.observe(now, window_visible);
            // Unlike a hidden window, a missing or unreachable window should
            // trigger recovery, even when it previously reported healthy.
            if !window_present || window_error.is_some() {
                let since = *state.window_error_since.get_or_insert(now);
                if now.saturating_sub(since) >= WINDOW_UNREACHABLE_TIMEOUT_MS {
                    action = HealthAction::Fail;
                }
            } else {
                state.window_error_since = None;
            }
            let stale_labels = if action == HealthAction::Healthy && !state.stale_labels.is_empty()
            {
                state.stale_labels.drain(..).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let debug_snapshot = if debug_enabled() {
                Some(format!(
                    "tick: attempt={} label={} present={} visible={} action={:?}{}",
                    state.tracker.attempt,
                    state.main_label,
                    window_present,
                    window_visible,
                    action,
                    window_error
                        .as_deref()
                        .map(|error| format!(" error={error}"))
                        .unwrap_or_default()
                ))
            } else {
                None
            };
            (action, presence_log, debug_snapshot, stale_labels)
        };
        if let Some(message) = presence_log {
            log_line(&message);
        }
        if let Some(snapshot) = debug_snapshot {
            log_line(&format!("[debug] {snapshot}"));
        }
        for label in stale_labels {
            if let Some(old) = app.get_webview_window(&label) {
                let _ = old.destroy();
                log_line(&format!(
                    "destroyed previous main window '{label}' after the replacement reported healthy"
                ));
            }
        }

        match action {
            HealthAction::Healthy | HealthAction::Wait => {}
            HealthAction::Probe => {
                let delivered = app
                    .get_webview_window(&main_label)
                    .map(|window| window.eval(PROBE_SCRIPT).is_ok())
                    .unwrap_or(false);
                if !delivered {
                    log_line("health probe could not be delivered to the main webview");
                    handle_failure(&app, &main_label);
                }
            }
            HealthAction::Fail => handle_failure(&app, &main_label),
        }
    }
}

fn handle_failure<R: Runtime>(app: &AppHandle<R>, failed_label: &str) {
    let (attempt, replacement) = {
        let mut state = lock_state();
        if state.degraded || state.recovering || state.main_label != failed_label {
            return;
        }
        let attempt = state.tracker.attempt;
        if !state.retry_attempted {
            state.retry_attempted = true;
            (attempt, Some(state.start_replacement(now_ms())))
        } else {
            state.recovering = true;
            (attempt, None)
        }
    };

    if let Some((next_attempt, old_label)) = replacement {
        log_line(&format!(
            "main webview failed the health check on attempt {attempt}; recreating the window with GPU acceleration disabled (attempt {next_attempt})"
        ));
        match rebuild_main_window(app, &old_label, true) {
            Ok(()) => {
                lock_state().recovering = false;
                log_line("GPU-disabled main window created; waiting for frontend handshake");
            }
            Err(error) => {
                log_line(&format!(
                    "GPU-disabled retry could not create a window: {error}"
                ));
                enter_fallback(app);
            }
        }
    } else {
        log_line(&format!(
            "main webview failed the health check on attempt {attempt} even after the GPU-disabled retry; switching to the browser panel"
        ));
        enter_fallback(app);
    }
}

fn rebuild_main_window<R: Runtime>(
    app: &AppHandle<R>,
    old_label: &str,
    gpu_disabled: bool,
) -> Result<(), String> {
    // Never destroy the previous main window before the replacement exists:
    // destroying the only window makes Tauri request an exit, and creating a
    // new WebView2 while the old one is still tearing down fails with
    // ERROR_INVALID_STATE (0x8007139F). Instead build the replacement under a
    // fresh label, hide the old window, and destroy it once the replacement
    // reports healthy.
    let new_label = main_window_label();
    if let Some(window) = app.get_webview_window(old_label) {
        let _ = window.hide();
    }

    debug_log(&format!(
        "rebuild: building replacement window '{new_label}' (gpu_disabled={gpu_disabled})"
    ));
    // Preserve platform-specific decorations and other main window settings.
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .cloned()
        .ok_or("missing main window configuration")?;
    config.label = new_label;
    #[allow(unused_mut)]
    let mut builder =
        WebviewWindowBuilder::from_config(app, &config).map_err(|error| error.to_string())?;

    if gpu_disabled {
        #[cfg(windows)]
        {
            builder = builder.additional_browser_args(GPU_DISABLED_BROWSER_ARGS);
            // WebView2 refuses to create an environment with different browser
            // options on a user data folder that another running environment
            // uses, so the retry gets its own data directory.
            if let Ok(dir) = app.path().app_local_data_dir() {
                builder = builder.data_directory(dir.join("EBWebView-gpu-off"));
            }
        }
        #[cfg(not(windows))]
        let _ = gpu_disabled;
    }

    let window = builder.build().map_err(|error| error.to_string())?;
    debug_log("rebuild: replacement window built");
    let _ = window.center();
    let _ = window.show();
    let _ = window.set_focus();
    debug_log("rebuild: show/focus queued");

    lock_state().window_present = true;
    Ok(())
}

fn enter_fallback<R: Runtime>(app: &AppHandle<R>) {
    // Hide the blank windows so the user is not left staring at them.
    let mut labels = vec![main_window_label()];
    labels.extend(lock_state().stale_labels.iter().cloned());
    labels.sort();
    labels.dedup();
    for label in labels {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.hide();
        }
    }

    let panel = ensure_panel_server();
    {
        let mut state = lock_state();
        state.degraded = true;
        state.recovering = false;
    }
    match panel {
        Ok(url) => {
            reveal_tray(app, Some(&url));
            log_line(&format!("fallback browser panel ready at {url}"));
            open_in_browser(&url);
        }
        Err(error) => {
            reveal_tray(app, None);
            log_line(&format!("browser panel failed to start: {error}"));
        }
    }
}

/// Start the embedded browser panel on the first free loopback port.
pub fn ensure_panel_server() -> Result<String, String> {
    let _start_guard = PANEL_START_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(url) = lock_state().panel_url.clone() {
        return Ok(url);
    }

    let mut last_error = String::new();
    for offset in 0..PANEL_PORT_ATTEMPTS {
        let port = PANEL_PORT_DEFAULT + offset;
        let address = format!("{PANEL_HOST}:{port}");
        match tiny_http::Server::http(&address) {
            Ok(server) => {
                std::thread::Builder::new()
                    .name("browser-panel".into())
                    .spawn(move || {
                        if let Err(error) = crate::web::run_server(server) {
                            log_line(&format!("browser panel server stopped: {error:#}"));
                        }
                    })
                    .map_err(|error| format!("failed to spawn browser panel thread: {error}"))?;
                let url = format!("http://{PANEL_HOST}:{port}");
                lock_state().panel_url = Some(url.clone());
                log_line(&format!("browser panel listening on {url}"));
                return Ok(url);
            }
            Err(error) => last_error = format!("{address}: {error}"),
        }
    }

    Err(format!(
        "no free port for the browser panel ({last_error})"
    ))
}

/// Open (and start, if needed) the browser panel from the tray menu.
pub fn open_browser_panel<R: Runtime>(app: &AppHandle<R>) {
    match ensure_panel_server() {
        Ok(url) => {
            reveal_tray(app, Some(&url));
            open_in_browser(&url);
        }
        Err(error) => log_line(&format!("could not start the browser panel: {error}")),
    }
}

/// Recreate the main window from the tray menu. The rebuild runs on a worker
/// thread so the main thread can process window creation events.
pub fn retry_window<R: Runtime>(app: &AppHandle<R>) {
    let (next_attempt, old_label) = {
        let mut state = lock_state();
        if state.recovering {
            return;
        }
        state.degraded = false;
        state.retry_attempted = false;
        state.start_replacement(now_ms())
    };
    log_line(&format!(
        "manual retry requested; recreating the main window (attempt {next_attempt})"
    ));

    let handle = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("webview-retry".into())
        .spawn(
            move || match rebuild_main_window(&handle, &old_label, false) {
                Ok(()) => {
                    lock_state().recovering = false;
                    reveal_tray(&handle, None);
                    log_line(
                        "manual retry created the main window; waiting for frontend handshake",
                    );
                }
                Err(error) => {
                    log_line(&format!(
                        "manual retry could not create the main window: {error}"
                    ));
                    enter_fallback(&handle);
                }
            },
        )
    {
        log_line(&format!("could not spawn the manual retry worker: {error}"));
        enter_fallback(app);
    }
}

fn open_in_browser(url: &str) {
    let url = url.to_string();
    std::thread::spawn(move || {
        if let Err(error) = webbrowser::open(&url) {
            log_line(&format!("could not open the system browser for {url}: {error}"));
        }
    });
}

fn reveal_tray<R: Runtime>(app: &AppHandle<R>, panel_url: Option<&str>) {
    crate::tray::show_fallback_state(app, panel_url);
}

/// Append a line to `~/.codex-locker/logs/webview-guard.log` (and stderr).
pub fn log_line(message: &str) {
    let line = format!(
        "[{}] {message}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
    );
    eprint!("[webview-guard] {line}");
    if let Ok(config_dir) = crate::auth::get_config_dir() {
        let log_dir = config_dir.join("logs");
        if std::fs::create_dir_all(&log_dir).is_ok() {
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_dir.join("webview-guard.log"))
            {
                let _ = file.write_all(line.as_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_fails_when_frontend_never_reports_ready() {
        let mut tracker = HealthTracker::new(1, 0);
        assert_eq!(tracker.observe(1_000, true), HealthAction::Wait);
        assert_eq!(
            tracker.observe(READY_TIMEOUT_MS - 1, true),
            HealthAction::Wait
        );
        assert_eq!(
            tracker.observe(READY_TIMEOUT_MS, true),
            HealthAction::Fail
        );
    }

    #[test]
    fn ready_handshake_keeps_session_healthy() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.on_ready(1, 800);
        let mut now = 1_000;
        while now < 60_000 {
            if now % HEARTBEAT_INTERVAL_MS == 0 {
                tracker.on_heartbeat(now);
            }
            assert_eq!(
                tracker.observe(now, true),
                HealthAction::Healthy,
                "at {now}ms"
            );
            now += 500;
        }
    }

    #[test]
    fn missed_heartbeats_trigger_probe_then_fail_without_pong() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.on_ready(1, 100);
        // First visible tick starts the grace clock.
        assert_eq!(tracker.observe(500, true), HealthAction::Healthy);
        let probe_at = 500 + HEARTBEAT_MISS_MS;
        assert_eq!(tracker.observe(probe_at - 1, true), HealthAction::Healthy);
        assert_eq!(tracker.observe(probe_at, true), HealthAction::Probe);
        assert_eq!(
            tracker.observe(probe_at + PROBE_TIMEOUT_MS - 1, true),
            HealthAction::Wait
        );
        assert_eq!(
            tracker.observe(probe_at + PROBE_TIMEOUT_MS, true),
            HealthAction::Fail
        );
    }

    #[test]
    fn heartbeat_after_probe_keeps_session_alive() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.on_ready(1, 100);
        assert_eq!(tracker.observe(500, true), HealthAction::Healthy);
        let probe_at = 500 + HEARTBEAT_MISS_MS;
        assert_eq!(tracker.observe(probe_at, true), HealthAction::Probe);
        // The probe script triggered a heartbeat from the page.
        tracker.on_heartbeat(probe_at + 50);
        assert_eq!(tracker.observe(probe_at + 500, true), HealthAction::Healthy);
    }

    #[test]
    fn hidden_window_pauses_checks_and_gets_grace_when_shown_again() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.on_ready(1, 100);
        assert_eq!(tracker.observe(500, true), HealthAction::Healthy);
        // Hidden for a long time: never fails while hidden.
        assert_eq!(tracker.observe(60_000, false), HealthAction::Wait);
        assert_eq!(tracker.observe(120_000, false), HealthAction::Wait);
        // Shown again: fresh grace window instead of an immediate probe/fail.
        assert_eq!(tracker.observe(130_000, true), HealthAction::Healthy);
        let probe_at = 130_000 + HEARTBEAT_MISS_MS;
        assert_eq!(tracker.observe(probe_at - 1, true), HealthAction::Healthy);
        assert_eq!(tracker.observe(probe_at, true), HealthAction::Probe);
    }

    #[test]
    fn retry_attempt_ignores_ready_from_previous_attempt() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.on_ready(1, 100);
        assert_eq!(tracker.observe(500, true), HealthAction::Healthy);

        tracker.start_attempt(2, 1_000);
        // A stale ready signal from attempt 1 must not mark attempt 2 ready.
        tracker.on_ready(1, 1_100);
        assert_eq!(tracker.observe(1_500, true), HealthAction::Wait);
        assert_eq!(
            tracker.observe(1_000 + READY_TIMEOUT_MS - 1, true),
            HealthAction::Wait
        );
        assert_eq!(
            tracker.observe(1_000 + READY_TIMEOUT_MS, true),
            HealthAction::Fail
        );
    }

    #[test]
    fn new_attempt_accepts_ready_and_heartbeats() {
        let mut tracker = HealthTracker::new(1, 0);
        tracker.start_attempt(2, 1_000);
        tracker.on_ready(2, 1_200);
        assert_eq!(tracker.observe(1_500, true), HealthAction::Healthy);
        tracker.on_heartbeat(10_000);
        assert_eq!(tracker.observe(10_200, true), HealthAction::Healthy);
    }

    #[test]
    fn replacement_accepts_early_ready_and_rejects_stale_signals() {
        let (attempt, previous) = lock_state().start_replacement(0);
        let label = format!("main-recovery-{attempt}");
        report_ready(&previous);
        assert_eq!(lock_state().tracker.ready_attempt, 0);
        report_ready(&label);
        assert_eq!(lock_state().tracker.ready_attempt, attempt);
        // Simulate an outstanding probe. The previous window cannot answer it.
        lock_state().tracker.probe_sent_ms = Some(42);
        heartbeat(&previous);
        assert_eq!(lock_state().tracker.probe_sent_ms, Some(42));
        heartbeat(&label);
        assert_eq!(lock_state().tracker.probe_sent_ms, None);
        let mut state = lock_state();
        state.recovering = false;
        assert_eq!(
            state.tracker.observe(READY_TIMEOUT_MS, true),
            HealthAction::Healthy
        );
    }

    #[test]
    fn gpu_disabled_args_keep_tauri_default_features() {
        assert!(GPU_DISABLED_BROWSER_ARGS.contains("--disable-gpu"));
        assert!(GPU_DISABLED_BROWSER_ARGS.contains("msWebOOUI"));
        assert!(GPU_DISABLED_BROWSER_ARGS.contains("msPdfOOUI"));
        assert!(GPU_DISABLED_BROWSER_ARGS.contains("msSmartScreenProtection"));
    }
}

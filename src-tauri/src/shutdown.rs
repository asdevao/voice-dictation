//! One-time process cleanup for the two pieces of native state that outlive the
//! code that created them: the global input hooks and the audio sessions the
//! app muted.
//!
//! Two entry points:
//!
//! - [`run_all`] runs the registered cleanups once, on every exit path (tray
//!   quit and restart, `quit_app`, `restart_app`, `RunEvent::Exit`).
//! - [`after_panic`] is called from the panic hook. It uses only primitives
//!   that cannot block on a lock the panicking thread may still hold.

use std::panic::{catch_unwind, AssertUnwindSafe};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Upper bound on one cleanup that talks to Windows services.
pub const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
/// Upper bound on the audio restore started from the panic hook.
const PANIC_RESTORE_TIMEOUT: Duration = Duration::from_secs(3);
/// Pause between two checks whether a helper thread has finished.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

type Cleanup = Box<dyn Fn() + Send + Sync>;

/// What happened to one registered cleanup during [`CleanupRegistry::take_and_run`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanupOutcome {
    /// The closure returned normally.
    Ran,
    /// The closure panicked; the remaining cleanups still run.
    Panicked,
    /// The closure did not finish within its time bound.
    TimedOut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub name: &'static str,
    pub outcome: CleanupOutcome,
}

/// Ordered set of named cleanups. The process-wide instance lives in
/// [`REGISTRY`]; the type itself has no global state so it can be tested.
#[derive(Default)]
pub struct CleanupRegistry {
    cleanups: Vec<(&'static str, Cleanup)>,
    muted_sessions_path: Option<PathBuf>,
}

impl CleanupRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a cleanup, replacing an earlier one registered under the same name.
    pub fn register(&mut self, name: &'static str, cleanup: impl Fn() + Send + Sync + 'static) {
        self.cleanups.retain(|(existing, _)| *existing != name);
        self.cleanups.push((name, Box::new(cleanup)));
    }

    pub fn set_muted_sessions_path(&mut self, path: PathBuf) {
        self.muted_sessions_path = Some(path);
    }

    pub fn is_empty(&self) -> bool {
        self.cleanups.is_empty()
    }

    /// Removes every cleanup and returns them in registration order. The list
    /// is taken out before anything runs, so a cleanup that registers another
    /// one, or a second call from another exit path, cannot deadlock.
    pub fn take(&mut self) -> Vec<(&'static str, Cleanup)> {
        std::mem::take(&mut self.cleanups)
    }

    #[cfg(test)]
    fn names(&self) -> Vec<&'static str> {
        self.cleanups.iter().map(|(name, _)| *name).collect()
    }

    #[cfg(test)]
    fn muted_sessions_path(&self) -> Option<&Path> {
        self.muted_sessions_path.as_deref()
    }
}

/// Runs the cleanups of a taken list, each once and in order.
fn run_list(
    list: Vec<(&'static str, Cleanup)>,
    reason: &str,
    bound: Duration,
) -> Vec<CleanupReport> {
    list.into_iter()
        .map(|(name, cleanup)| CleanupReport {
            name,
            outcome: run_one(name, reason, cleanup, bound),
        })
        .collect()
}

/// Runs one cleanup on a helper thread and waits at most `bound` for it. The
/// helper thread isolates the caller from a cleanup that blocks on an
/// unresponsive Windows service, so the process can always exit.
fn run_one(name: &'static str, reason: &str, cleanup: Cleanup, bound: Duration) -> CleanupOutcome {
    let started = Instant::now();
    let reason = reason.to_string();
    let worker = thread::Builder::new()
        .name(format!("vd-cleanup-{name}"))
        .spawn(move || {
            let outcome = match catch_unwind(AssertUnwindSafe(cleanup)) {
                Ok(()) => CleanupOutcome::Ran,
                Err(payload) => {
                    tracing::error!(
                        cleanup = name,
                        reason = %reason,
                        payload = %panic_message(payload.as_ref()),
                        "Cleanup panicked"
                    );
                    CleanupOutcome::Panicked
                }
            };
            if outcome == CleanupOutcome::Ran {
                tracing::info!(cleanup = name, reason = %reason, "Cleanup finished");
            }
            outcome
        });
    match worker {
        Err(err) => {
            tracing::error!(cleanup = name, error = %err, "Could not start the cleanup thread");
            CleanupOutcome::Panicked
        }
        Ok(handle) => {
            if wait_finished(&handle, bound) {
                match handle.join() {
                    Ok(outcome) => {
                        tracing::debug!(
                            cleanup = name,
                            elapsed_ms = started.elapsed().as_millis() as u64,
                            "Cleanup thread joined"
                        );
                        outcome
                    }
                    Err(_) => CleanupOutcome::Panicked,
                }
            } else {
                tracing::error!(
                    cleanup = name,
                    timeout_ms = bound.as_millis() as u64,
                    "Cleanup did not finish in time; it is left to end with the process"
                );
                CleanupOutcome::TimedOut
            }
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Waits until `handle` reports its thread finished or `bound` passes.
fn wait_finished(handle: &JoinHandle<CleanupOutcome>, bound: Duration) -> bool {
    let deadline = Instant::now() + bound;
    loop {
        if handle.is_finished() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return handle.is_finished();
        }
        thread::sleep(POLL_INTERVAL.min(remaining));
    }
}

/* -------------------------------------------------------------------------- */
/* Process-wide instance                                                      */
/* -------------------------------------------------------------------------- */

static REGISTRY: Mutex<CleanupRegistry> = Mutex::new(CleanupRegistry {
    cleanups: Vec::new(),
    muted_sessions_path: None,
});

/// Set while [`after_panic`] runs, so a panic inside it cannot recurse.
static IN_PANIC_HANDLER: AtomicBool = AtomicBool::new(false);

fn registry() -> MutexGuard<'static, CleanupRegistry> {
    REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Path of the muted-session journal, needed by the panic hook when no
/// application state is reachable any more.
pub fn set_muted_sessions_path(path: PathBuf) {
    registry().set_muted_sessions_path(path);
}

/// Registers a cleanup to run once on exit. Registering the same name twice
/// replaces the earlier cleanup.
pub fn register(name: &'static str, cleanup: impl Fn() + Send + Sync + 'static) {
    registry().register(name, cleanup);
}

/// `true` while at least one cleanup has not run yet.
pub fn is_pending() -> bool {
    !registry().is_empty()
}

/// Runs every registered cleanup once and returns what happened to each. A
/// later call returns an empty list. No lock is held while a cleanup runs, so
/// the panic hook can always reach the registry.
pub fn run_all(reason: &str) -> Vec<CleanupReport> {
    let list = registry().take();
    run_list(list, reason, CLEANUP_TIMEOUT)
}

/// Logs the cleanups that failed, panicked or did not finish.
pub fn log_failures(reports: &[CleanupReport]) {
    for report in reports {
        if report.outcome != CleanupOutcome::Ran {
            tracing::error!(
                cleanup = report.name,
                outcome = ?report.outcome,
                "Cleanup before exit did not complete"
            );
        }
    }
}

/// Panic-hook counterpart of [`run_all`], for a panic on the thread named
/// `thread_name` (what `std::thread::current().name()` returns there).
///
/// It must not touch Tauri application state or any lock the panicking thread
/// may hold, so it calls only primitives that need neither:
///
/// - When the hotkey worker thread panicked, the low-level hooks are removed
///   at once (their owner is in a broken state) and the hook supervisor is
///   told not to start them again; the global hotkeys then stay unavailable
///   until the app is restarted, which is logged as an error. A panic in any
///   other thread leaves the hooks installed, so the hotkeys keep working.
/// - The sessions listed in the muted-session journal are unmuted in every
///   case.
pub fn after_panic_in(thread_name: Option<&str>) {
    if IN_PANIC_HANDLER.swap(true, Ordering::SeqCst) {
        return;
    }
    let muted_sessions_path = registry().muted_sessions_path.clone();
    let actions = actions_for_panic(thread_name, muted_sessions_path.is_some());

    #[cfg(windows)]
    {
        let thread = thread_name.unwrap_or("<unnamed>");
        if actions.remove_hooks {
            crate::win32::hotkey::disable_hooks_after_worker_panic();
            tracing::error!(
                thread,
                "The hotkey worker thread panicked: global hotkeys are disabled until the app is restarted"
            );
        } else {
            tracing::debug!(
                thread,
                "A thread panicked; the global input hooks stay installed"
            );
        }
    }
    #[cfg(not(windows))]
    let _ = thread_name;

    // The path is kept: a later session may mute audio again, and a later
    // panic must restore that too.
    if actions.restore_audio {
        if let Some(path) = muted_sessions_path {
            restore_after_panic(path);
        }
    }
    IN_PANIC_HANDLER.store(false, Ordering::SeqCst);
}

/// [`after_panic_in`] for the thread it is called on; the panic hook runs on
/// the panicking thread.
pub fn after_panic() {
    after_panic_in(std::thread::current().name());
}

/// Cleanups a panic triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanicActions {
    /// Remove the global input hooks.
    pub remove_hooks: bool,
    /// Unmute the sessions in the muted-session journal.
    pub restore_audio: bool,
}

/// Decides what a panic on `thread_name` triggers. Only the hotkey worker
/// thread's panic removes the hooks; the muted audio is restored in every
/// case, as long as a journal path was recorded.
pub fn actions_for_panic(thread_name: Option<&str>, has_muted_journal: bool) -> PanicActions {
    PanicActions {
        remove_hooks: effect_for_panic(thread_name) == PanicEffect::RemoveHooks,
        restore_audio: has_muted_journal,
    }
}

/// What a panic means for the global input hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanicEffect {
    /// The hooks are removed: the thread that drives the hotkeys is broken.
    RemoveHooks,
    /// The hooks stay installed: an unrelated thread panicked.
    KeepHooks,
}

/// Decides what happens to the global input hooks when the thread
/// `thread_name` panicked. A panic in any other thread (tokio worker, Tauri
/// IPC thread, UI thread, the hook thread itself, which is restarted by its
/// supervisor) must not disable the hotkeys.
pub fn effect_for_panic(thread_name: Option<&str>) -> PanicEffect {
    if thread_name == Some(crate::win32::hotkey::HOTKEY_WORKER_THREAD_NAME) {
        PanicEffect::RemoveHooks
    } else {
        PanicEffect::KeepHooks
    }
}

/// Unmutes the sessions in the journal on a helper thread with a time bound,
/// because a panic hook must never hang the thread that is unwinding. The
/// journal itself is only cleared when every session was restored, so a run
/// that does not complete is finished by the recovery at the next start.
#[cfg(windows)]
fn restore_after_panic(path: PathBuf) {
    let worker = thread::Builder::new()
        .name("vd-audio-panic-restore".to_string())
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                crate::win32::audio_mute::emergency_restore_persisted(path.clone())
            }));
            match result {
                Ok(()) => CleanupOutcome::Ran,
                Err(payload) => {
                    tracing::error!(
                        payload = %panic_message(payload.as_ref()),
                        "Restoring muted audio after a panic panicked"
                    );
                    CleanupOutcome::Panicked
                }
            }
        });
    match worker {
        Ok(handle) => {
            if wait_finished(&handle, PANIC_RESTORE_TIMEOUT) {
                tracing::info!("Audio sessions muted by this app were restored after a panic");
            } else {
                tracing::error!(
                    "Restoring muted audio after a panic did not finish; the muted-session journal is kept for the next start"
                );
            }
        }
        Err(err) => tracing::error!(error = %err, "Could not start the audio restore thread"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Runs the cleanups of `registry` with a generous time bound.
    fn run(registry: &mut CleanupRegistry) -> Vec<CleanupReport> {
        run_list(registry.take(), "test", Duration::from_secs(5))
    }

    #[test]
    fn cleanups_run_once_in_registration_order() {
        let mut registry = CleanupRegistry::new();
        let order = Arc::new(Mutex::new(Vec::new()));
        for name in ["first", "second", "third"] {
            let order = Arc::clone(&order);
            registry.register(name, move || {
                order.lock().unwrap().push(name);
            });
        }
        assert!(!registry.is_empty());
        assert_eq!(registry.names(), vec!["first", "second", "third"]);

        assert_eq!(
            run(&mut registry),
            vec![
                CleanupReport {
                    name: "first",
                    outcome: CleanupOutcome::Ran
                },
                CleanupReport {
                    name: "second",
                    outcome: CleanupOutcome::Ran
                },
                CleanupReport {
                    name: "third",
                    outcome: CleanupOutcome::Ran
                },
            ]
        );
        assert_eq!(*order.lock().unwrap(), vec!["first", "second", "third"]);

        // Nothing is left: a second exit path is a no-op.
        assert!(registry.is_empty());
        assert!(run(&mut registry).is_empty());
        assert_eq!(order.lock().unwrap().len(), 3);
    }

    #[test]
    fn registering_the_same_name_replaces_the_cleanup() {
        let mut registry = CleanupRegistry::new();
        let order = Arc::new(Mutex::new(Vec::new()));
        let first = Arc::clone(&order);
        registry.register("audio", move || {
            first.lock().unwrap().push("old");
        });
        let second = Arc::clone(&order);
        registry.register("audio", move || {
            second.lock().unwrap().push("new");
        });
        assert_eq!(registry.names(), vec!["audio"]);
        assert_eq!(
            run(&mut registry),
            vec![CleanupReport {
                name: "audio",
                outcome: CleanupOutcome::Ran
            }]
        );
        assert_eq!(*order.lock().unwrap(), vec!["new"]);
    }

    #[test]
    fn a_panicking_cleanup_is_reported_and_does_not_stop_the_others() {
        let mut registry = CleanupRegistry::new();
        registry.register("before", || {});
        registry.register("panics", || {
            panic!("cleanup failure for the test");
        });
        let after = Arc::new(Mutex::new(false));
        let flag = Arc::clone(&after);
        registry.register("after", move || {
            *flag.lock().unwrap() = true;
        });

        assert_eq!(
            run(&mut registry),
            vec![
                CleanupReport {
                    name: "before",
                    outcome: CleanupOutcome::Ran
                },
                CleanupReport {
                    name: "panics",
                    outcome: CleanupOutcome::Panicked
                },
                CleanupReport {
                    name: "after",
                    outcome: CleanupOutcome::Ran
                },
            ]
        );
        assert!(*after.lock().unwrap());
    }

    #[test]
    fn a_cleanup_that_never_finishes_times_out_without_blocking_the_caller() {
        let mut registry = CleanupRegistry::new();
        registry.register("stuck", || {
            thread::sleep(Duration::from_secs(30));
        });
        let started = Instant::now();
        let reports = run_list(registry.take(), "test", Duration::from_millis(30));
        assert_eq!(
            reports,
            vec![CleanupReport {
                name: "stuck",
                outcome: CleanupOutcome::TimedOut
            }]
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        // The timed-out cleanup is not re-run by a later exit path.
        assert!(registry.is_empty());
    }

    #[test]
    fn a_running_cleanup_can_register_a_follow_up_without_deadlocking() {
        let shared = Arc::new(Mutex::new(CleanupRegistry::new()));
        let hits = Arc::new(Mutex::new(Vec::new()));
        let outer_shared = Arc::clone(&shared);
        let outer_hits = Arc::clone(&hits);
        shared.lock().unwrap().register("outer", move || {
            outer_hits.lock().unwrap().push("outer ran");
            let follow_hits = Arc::clone(&outer_hits);
            outer_shared.lock().unwrap().register("follow-up", move || {
                follow_hits.lock().unwrap().push("follow-up ran");
            });
        });

        // The list is taken under the lock and run without it, exactly as
        // `run_all` does, so the running cleanup can reach the registry.
        let first_list = shared.lock().unwrap().take();
        let first_run = run_list(first_list, "test", Duration::from_secs(5));
        assert_eq!(first_run.len(), 1);
        assert!(matches!(first_run[0].outcome, CleanupOutcome::Ran));
        assert_eq!(*hits.lock().unwrap(), vec!["outer ran"]);

        let second_list = shared.lock().unwrap().take();
        let second_run = run_list(second_list, "test", Duration::from_secs(5));
        assert_eq!(second_run.len(), 1);
        assert_eq!(*hits.lock().unwrap(), vec!["outer ran", "follow-up ran"]);
    }

    #[test]
    fn muted_sessions_path_is_remembered() {
        let mut registry = CleanupRegistry::new();
        assert!(registry.muted_sessions_path().is_none());
        registry.set_muted_sessions_path(PathBuf::from("C:\\data\\muted.json"));
        assert_eq!(
            registry.muted_sessions_path(),
            Some(Path::new("C:\\data\\muted.json"))
        );
    }

    #[test]
    fn wait_finished_returns_for_an_ended_thread() {
        let handle = thread::spawn(|| CleanupOutcome::Ran);
        // Wait for the thread to end without consuming the handle.
        while !handle.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(wait_finished(&handle, Duration::from_secs(1)));
        assert!(handle.is_finished());
    }

    #[test]
    fn panic_message_reads_string_payloads() {
        assert_eq!(panic_message(&"plain".to_string()), "plain");
        assert_eq!(panic_message(&"borrowed"), "borrowed");
        assert_eq!(panic_message(&42_u8), "non-string panic payload");
    }

    /// Serializes the tests that call `after_panic_in`, because they read and
    /// write the process-wide teardown record of the hook module.
    static PANIC_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn only_a_panic_in_the_hotkey_worker_thread_removes_the_hooks() {
        assert_eq!(
            effect_for_panic(Some(crate::win32::hotkey::HOTKEY_WORKER_THREAD_NAME)),
            PanicEffect::RemoveHooks
        );
    }

    #[test]
    fn a_panic_in_an_unrelated_thread_keeps_the_hooks() {
        for thread in [
            Some("tokio-runtime-worker"),
            Some(crate::win32::hotkey::HOOK_THREAD_NAME),
            Some("hotkey-supervisor"),
            Some("main"),
            Some(""),
            None,
        ] {
            assert_eq!(
                effect_for_panic(thread),
                PanicEffect::KeepHooks,
                "thread {thread:?}"
            );
        }
    }

    #[test]
    fn muted_audio_is_restored_after_every_panic() {
        let worker = Some(crate::win32::hotkey::HOTKEY_WORKER_THREAD_NAME);
        assert_eq!(
            actions_for_panic(worker, true),
            PanicActions {
                remove_hooks: true,
                restore_audio: true
            }
        );
        assert_eq!(
            actions_for_panic(Some("tokio-runtime-worker"), true),
            PanicActions {
                remove_hooks: false,
                restore_audio: true
            }
        );
        // Without a recorded journal path there is nothing to restore, and
        // the hooks decision does not depend on the journal.
        assert_eq!(
            actions_for_panic(worker, false),
            PanicActions {
                remove_hooks: true,
                restore_audio: false
            }
        );
        assert_eq!(
            actions_for_panic(None, false),
            PanicActions {
                remove_hooks: false,
                restore_audio: false
            }
        );
    }

    #[test]
    fn a_panic_reported_for_an_unrelated_thread_does_not_remove_the_hooks() {
        let _guard = PANIC_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let teardowns_before = crate::win32::hotkey::teardown_count();

        after_panic_in(Some("unit-test-thread"));

        assert_eq!(crate::win32::hotkey::teardown_count(), teardowns_before);
    }

    #[test]
    fn a_panic_reported_for_the_hotkey_worker_thread_removes_the_hooks() {
        let _guard = PANIC_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let teardowns_before = crate::win32::hotkey::teardown_count();

        after_panic_in(Some(crate::win32::hotkey::HOTKEY_WORKER_THREAD_NAME));

        assert_eq!(crate::win32::hotkey::teardown_count(), teardowns_before + 1);
        assert_eq!(
            crate::win32::hotkey::last_teardown_reason(),
            Some(crate::win32::hotkey::HookTeardownReason::WorkerPanic)
        );
    }

    #[test]
    fn the_global_registry_runs_a_cleanup_only_once() {
        let hits = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&hits);
        register("global-once-test", move || {
            *counter.lock().unwrap() += 1;
        });
        assert!(is_pending());
        assert_eq!(
            run_all("unit test").len(),
            1,
            "no other test may leave a cleanup in the global registry"
        );
        assert!(run_all("unit test again").is_empty());
        assert!(!is_pending());
        assert_eq!(*hits.lock().unwrap(), 1);
    }
}

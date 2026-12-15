//! Detection of changes of the system default recording device.
//!
//! Windows reports default device changes through
//! `IMMNotificationClient::OnDefaultDeviceChanged`. A device switch usually
//! arrives as a burst of callbacks (endpoint removed, endpoint added, default
//! set), so events are collected for [`MIC_CHANGE_DEBOUNCE_MS`] and reported
//! once. The COM callback only records the event and wakes the listener
//! thread; the decision logic runs on that thread and is free of COM calls,
//! so it is unit tested without an audio device.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows_core::{implement, PCWSTR};

/// Events closer together than this are reported as one change.
pub const MIC_CHANGE_DEBOUNCE_MS: u64 = 500;

/// Name of the thread that owns the COM registration.
pub const MIC_CHANGE_THREAD_NAME: &str = "vd-mic-change";

/// Upper bound for waiting for the listener thread to unregister its callback.
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

/// Upper bound for the listener thread to register its callback.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Failure while starting the listener.
#[derive(Debug)]
pub enum MicChangeError {
    Com(windows_core::Error),
    Start(String),
}

impl std::fmt::Display for MicChangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Com(err) => write!(f, "default microphone listener COM error: {err}"),
            Self::Start(message) => write!(f, "default microphone listener: {message}"),
        }
    }
}

impl std::error::Error for MicChangeError {}

impl From<windows_core::Error> for MicChangeError {
    fn from(err: windows_core::Error) -> Self {
        Self::Com(err)
    }
}

/// Outcome of looking at the pending event at a point in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Poll {
    /// No event is pending.
    Idle,
    /// An event is pending; the next check is due in the given number of
    /// milliseconds.
    Waiting(u64),
    /// The debounce window elapsed; carries the device id reported by the
    /// latest event (`None` when the system has no default recording device).
    Ready(Option<String>),
}

/// Collects default device events until the debounce window has passed.
#[derive(Debug, Default)]
pub struct Debouncer {
    pending: Option<(Option<String>, u64)>,
}

impl Debouncer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an event; a newer event replaces a pending one, so a burst of
    /// events within the window results in one report that carries the newest
    /// device id.
    pub fn record(&mut self, device_id: Option<String>, now_ms: u64) {
        self.pending = Some((device_id, now_ms));
    }

    pub fn poll(&mut self, now_ms: u64, debounce_ms: u64) -> Poll {
        let Some((_, last_event_ms)) = self.pending else {
            return Poll::Idle;
        };
        let due_ms = last_event_ms.saturating_add(debounce_ms);
        if now_ms < due_ms {
            return Poll::Waiting(due_ms - now_ms);
        }
        let device_id = self.pending.take().and_then(|(id, _)| id);
        Poll::Ready(device_id)
    }
}

/// What to do about a debounced default device change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicChangeDecision {
    /// Nothing changed since the last report, dictation is running, or the
    /// system has no default recording device.
    Ignore,
    /// Show the system notification.
    Notify,
}

/// Decides whether a debounced change deserves a notification.
///
/// `last_notified` always moves to the new default id, so a change that is
/// not notified (dictation running) is not reported later either.
pub fn decide(
    last_notified: &mut Option<String>,
    new_default: Option<&str>,
    dictation_busy: bool,
) -> MicChangeDecision {
    if last_notified.as_deref() == new_default {
        return MicChangeDecision::Ignore;
    }
    *last_notified = new_default.map(str::to_owned);
    // Losing the only microphone leaves no default device; that is not a
    // switch to another microphone and gets no notification.
    if new_default.is_none() || dictation_busy {
        return MicChangeDecision::Ignore;
    }
    MicChangeDecision::Notify
}

/// Current time in milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

struct ListenerShared {
    debouncer: Mutex<Debouncer>,
    wake: Sender<()>,
    stop: AtomicBool,
}

impl ListenerShared {
    fn debouncer(&self) -> MutexGuard<'_, Debouncer> {
        self.debouncer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[implement(IMMNotificationClient)]
struct DefaultDeviceClient {
    shared: Arc<ListenerShared>,
}

impl IMMNotificationClient_Impl for DefaultDeviceClient_Impl {
    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _dwnewstate: DEVICE_STATE,
    ) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows_core::Result<()> {
        // Capture direction, console role: the microphone a recording
        // application gets when it asks for the default device.
        if flow != eCapture || role != eConsole {
            return Ok(());
        }
        // An empty id means "no default device".
        let device_id = if pwstrdefaultdeviceid.is_null() {
            None
        } else {
            unsafe { pwstrdefaultdeviceid.to_string() }
                .ok()
                .filter(|id| !id.is_empty())
        };
        {
            let mut debouncer = self.shared.debouncer();
            debouncer.record(device_id, now_ms());
        }
        let _ = self.shared.wake.try_send(());
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows_core::Result<()> {
        Ok(())
    }
}

/// Keeps the listener thread alive; dropping it stops the listener.
pub struct MicChangeWatcher {
    shared: Arc<ListenerShared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl MicChangeWatcher {
    /// Signals the listener thread and waits for it to unregister the COM
    /// callback. Returns `false` when the thread did not stop in time.
    pub fn stop(mut self) -> bool {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.shared.wake.send(());
        let Some(thread) = self.thread.take() else {
            return true;
        };
        let (done_tx, done_rx) = crossbeam_channel::bounded::<()>(1);
        std::thread::spawn(move || {
            let _ = thread.join();
            let _ = done_tx.send(());
        });
        let stopped = done_rx.recv_timeout(STOP_TIMEOUT).is_ok();
        if !stopped {
            tracing::error!(
                thread = MIC_CHANGE_THREAD_NAME,
                "Default microphone listener did not stop before the exit time bound"
            );
        }
        stopped
    }
}

impl Drop for MicChangeWatcher {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.shared.stop.store(true, Ordering::SeqCst);
            let _ = self.shared.wake.send(());
        }
    }
}

/// Current default recording device id, or `None` when there is none.
///
/// # Safety
/// The caller is on a thread with COM initialized.
unsafe fn default_capture_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    let device = enumerator
        .GetDefaultAudioEndpoint(eCapture, eConsole)
        .ok()?;
    let id = device.GetId().ok()?;
    let text = id.to_string().ok().filter(|text| !text.is_empty());
    if !id.is_null() {
        // The id string is allocated by COM and belongs to the caller.
        CoTaskMemFree(Some(id.0 as *const core::ffi::c_void));
    }
    text
}

/// Runs the listener until `stop` is set.
///
/// `ready` receives the registration result. Must run on a thread with COM
/// initialized.
unsafe fn listen(
    shared: &Arc<ListenerShared>,
    wake_rx: &Receiver<()>,
    dictation_busy: &dyn Fn() -> bool,
    on_change: &mut dyn FnMut(),
    ready: &Sender<Result<(), MicChangeError>>,
) {
    let mut run = || -> Result<(), MicChangeError> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mut last_notified = default_capture_id(&enumerator);
        let callback: IMMNotificationClient = DefaultDeviceClient {
            shared: Arc::clone(shared),
        }
        .into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&callback)? };
        tracing::info!(
            device = last_notified.as_deref().unwrap_or("<none>"),
            "Listening for default microphone changes"
        );
        let _ = ready.send(Ok(()));

        loop {
            if shared.stop.load(Ordering::SeqCst) {
                break;
            }
            let wait_ms = {
                let mut debouncer = shared.debouncer();
                match debouncer.poll(now_ms(), MIC_CHANGE_DEBOUNCE_MS) {
                    Poll::Idle => None,
                    Poll::Waiting(ms) => Some(ms),
                    Poll::Ready(device_id) => {
                        let decision =
                            decide(&mut last_notified, device_id.as_deref(), dictation_busy());
                        if decision == MicChangeDecision::Notify {
                            tracing::info!(
                                device = device_id.as_deref().unwrap_or("<none>"),
                                "System default microphone changed"
                            );
                            on_change();
                        }
                        Some(0)
                    }
                }
            };
            match wait_ms {
                Some(0) => continue,
                Some(ms) => {
                    let _ = wake_rx.recv_timeout(Duration::from_millis(ms.max(1)));
                }
                None => {
                    if wake_rx.recv().is_err() {
                        shared.stop.store(true, Ordering::SeqCst);
                    }
                }
            }
        }

        // The callback must be gone before COM is torn down on this thread.
        let unregister = enumerator.UnregisterEndpointNotificationCallback(&callback);
        if let Err(err) = unregister {
            tracing::warn!(error = %err, "Could not unregister the default microphone listener");
        }
        drop(callback);
        Ok(())
    };
    if let Err(err) = run() {
        let _ = ready.send(Err(err));
    }
}

/// Starts the listener thread and waits until the callback is registered.
///
/// `dictation_busy` is read on the listener thread right before a
/// notification; `on_change` runs on the listener thread and must return
/// quickly (it hands the notification to the notification system).
pub fn start(
    dictation_busy: Box<dyn Fn() -> bool + Send>,
    mut on_change: Box<dyn FnMut() + Send>,
) -> Result<MicChangeWatcher, MicChangeError> {
    let (wake_tx, wake_rx) = crossbeam_channel::unbounded::<()>();
    let shared = Arc::new(ListenerShared {
        debouncer: Mutex::new(Debouncer::new()),
        wake: wake_tx,
        stop: AtomicBool::new(false),
    });
    let (ready_tx, ready_rx) = crossbeam_channel::bounded::<Result<(), MicChangeError>>(1);
    let thread_shared = Arc::clone(&shared);
    let thread = std::thread::Builder::new()
        .name(MIC_CHANGE_THREAD_NAME.into())
        .spawn(move || unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(err) = initialized.ok() {
                tracing::error!(error = %err, "COM could not be initialized for the default microphone listener");
                let _ = ready_tx.send(Err(MicChangeError::Com(err)));
                return;
            }
            listen(
                &thread_shared,
                &wake_rx,
                &*dictation_busy,
                &mut *on_change,
                &ready_tx,
            );
            CoUninitialize();
        })
        .map_err(|err| MicChangeError::Start(err.to_string()))?;
    match ready_rx.recv_timeout(START_TIMEOUT) {
        Ok(Ok(())) => Ok(MicChangeWatcher {
            shared,
            thread: Some(thread),
        }),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            shared.stop.store(true, Ordering::SeqCst);
            Err(MicChangeError::Start(
                "the listener thread did not register its callback in time".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_inside_the_window_are_reported_once_with_the_newest_device() {
        let mut debouncer = Debouncer::new();
        assert_eq!(debouncer.poll(0, 500), Poll::Idle);
        debouncer.record(Some("mic-a".into()), 1_000);
        debouncer.record(Some("mic-b".into()), 1_200);
        debouncer.record(Some("mic-c".into()), 1_450);
        assert_eq!(debouncer.poll(1_600, 500), Poll::Waiting(350));
        assert_eq!(
            debouncer.poll(1_950, 500),
            Poll::Ready(Some("mic-c".into()))
        );
        assert_eq!(debouncer.poll(1_951, 500), Poll::Idle);
    }

    #[test]
    fn events_far_apart_are_reported_separately() {
        let mut debouncer = Debouncer::new();
        debouncer.record(Some("mic-a".into()), 0);
        assert_eq!(debouncer.poll(500, 500), Poll::Ready(Some("mic-a".into())));
        debouncer.record(Some("mic-b".into()), 5_000);
        assert_eq!(debouncer.poll(5_499, 500), Poll::Waiting(1));
        assert_eq!(
            debouncer.poll(5_500, 500),
            Poll::Ready(Some("mic-b".into()))
        );
    }

    #[test]
    fn a_missing_default_device_is_passed_through() {
        let mut debouncer = Debouncer::new();
        debouncer.record(None, 10);
        assert_eq!(debouncer.poll(510, 500), Poll::Ready(None));
    }

    #[test]
    fn an_unchanged_device_is_not_reported() {
        let mut last = Some("mic-a".into());
        assert_eq!(
            decide(&mut last, Some("mic-a"), false),
            MicChangeDecision::Ignore
        );
        let mut last = None;
        assert_eq!(decide(&mut last, None, false), MicChangeDecision::Ignore);
    }

    #[test]
    fn a_new_device_is_reported_when_idle() {
        let mut last = Some("mic-a".into());
        assert_eq!(
            decide(&mut last, Some("mic-b"), false),
            MicChangeDecision::Notify
        );
        assert_eq!(last.as_deref(), Some("mic-b"));
    }

    #[test]
    fn a_new_device_during_dictation_is_skipped_and_not_reported_later() {
        let mut last = Some("mic-a".into());
        assert_eq!(
            decide(&mut last, Some("mic-b"), true),
            MicChangeDecision::Ignore
        );
        // The same id seen again after the session is not a new change.
        assert_eq!(
            decide(&mut last, Some("mic-b"), false),
            MicChangeDecision::Ignore
        );
    }

    #[test]
    fn losing_the_only_microphone_is_not_a_switch() {
        let mut last = Some("mic-a".into());
        assert_eq!(decide(&mut last, None, false), MicChangeDecision::Ignore);
        assert_eq!(last, None);
        // Plugging one back in is reported.
        assert_eq!(
            decide(&mut last, Some("mic-a"), false),
            MicChangeDecision::Notify
        );
    }

    #[test]
    fn the_first_device_is_reported_when_the_listener_started_without_one() {
        let mut last = None;
        assert_eq!(
            decide(&mut last, Some("mic-a"), false),
            MicChangeDecision::Notify
        );
    }

    #[test]
    fn the_debounce_window_is_the_specified_500_milliseconds() {
        assert_eq!(MIC_CHANGE_DEBOUNCE_MS, 500);
    }
}

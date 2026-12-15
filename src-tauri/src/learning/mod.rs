//! Learning features driven by global input activity:
//!
//! - **Typing hint (R42).** After 60 plain key presses inside an editable
//!   control within 20 seconds, when voice input has not been used for at
//!   least 10 minutes, a notice at the top of the screen names the dictate
//!   hotkey. It is shown at most 3 times a day and not again on a day the
//!   user closed it.
//! - **Automatic hot words (R43).** When the user edits the text within 15
//!   seconds after an automatic paste, the words they added are written to
//!   the dictionary with source `auto`, announced by a notice with undo.
//!
//! [`engine::LearningEngine`] holds the decisions and is pure. This module
//! owns the thread that runs it, the counters kept between application runs
//! and the adapters for the input hook (called on the hotkey worker thread)
//! and the paste worker. Those adapters only put a message into a queue; the
//! UI Automation reads and the window calls happen on the learning thread.
//!
//! Key codes are counted and never logged or stored.

pub mod engine;
pub mod hot_words;
pub mod typing_hint;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ::windows::Win32::UI::Input::KeyboardAndMouse::VK_Z;
use chrono::{Local, Utc};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Wry};

use crate::db::Database;
use crate::dictation::{DictationNotifier, TauriNotifier};
use crate::platform::TargetEditability;
use crate::state::AppState;
use crate::tray::format_binding;
use crate::types::{
    DictationState, HotWord, HotWordToastItem, ToastNoticeKind, ToastNoticeShowPayload, UiLanguage,
};
use crate::win32::foreground;
use crate::win32::hotkey::{InputObserver, ObservedInput};
use crate::win32::paste::PasteListener;
use crate::win32::uia;
use crate::windows;

use self::engine::{Actions, FocusProbe, LearningEngine, ProbeKind};
use self::hot_words::TOAST_DURATION_MS;
use self::typing_hint::{
    may_show_hint, record_hint_dismissed, record_hint_shown, HintGate, TypingHintState,
};

/// Name of the thread that runs the learning decisions.
pub const LEARNING_THREAD_NAME: &str = "vd-learning";

/// File with the data kept between application runs, in the application data
/// directory.
pub const STATE_FILE_NAME: &str = "learning_state.json";

/// The backend hides a typing hint that the user did not close after this
/// time, so the notice cannot stay on top of every window indefinitely.
pub const TYPING_HINT_SAFETY_HIDE_MS: u64 = 30_000;

/// Extra time before the backend hides a notice with a countdown that the
/// frontend did not close.
pub const NOTICE_HIDE_MARGIN_MS: u64 = 500;

/// Upper bound for one read of the focused control.
const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(120);

/// Upper bound for waiting for the learning thread to stop.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// What the paste worker reports after a successful automatic paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteRecord {
    /// Foreground root window handle that received the paste.
    pub window: String,
    /// UI Automation runtime identifier of the focused control.
    pub control_id: Vec<i32>,
    pub pasted_text: String,
    /// Text of the control right after the paste; `None` when it could not
    /// be read (such pastes are not observed).
    pub text_after_paste: Option<String>,
    pub pasted_at_ms: u64,
}

/// Data kept between application runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LearningState {
    /// Start time of the most recent dictation (milliseconds since the Unix
    /// epoch). Kept across restarts, so a restart does not count as "voice
    /// input has not been used".
    pub last_dictation_started_ms: Option<i64>,
    pub typing_hint: TypingHintState,
}

/// The notice currently on screen, as far as the backend knows.
#[derive(Debug, Clone, Copy, Default)]
struct Notice {
    kind: Option<ToastNoticeKind>,
    /// Time at which the backend hides the notice itself.
    hide_at_ms: Option<u64>,
}

/// State shared by the learning thread, the adapters and the commands.
struct Shared {
    state_path: PathBuf,
    persisted: Mutex<LearningState>,
    notice: Mutex<Notice>,
    /// Set by the notifier on the dictation thread and stored by the learning
    /// thread, which owns [`Shared::persisted`].
    last_dictation_started_ms: AtomicI64,
    /// Mirror of `LearningEngine::is_observing_paste` for the adapters.
    observing: AtomicBool,
}

impl Shared {
    fn notice_is_showing(&self) -> bool {
        lock(&self.notice).kind.is_some()
    }
}

enum Message {
    Input(ObservedInput),
    Pasted(PasteRecord),
    /// The last dictation start time changed, or a gate changed.
    Wake,
    Stop,
}

/// Handle of the learning thread, shared by the adapters and the commands.
pub struct LearningHandle {
    tx: Sender<Message>,
    shared: Arc<Shared>,
    running: AtomicBool,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl LearningHandle {
    /// Records that the user closed the notice `kind`. A closed typing hint
    /// is not shown again on the same day.
    pub fn dismiss(&self, kind: ToastNoticeKind) {
        let was_showing = {
            let mut notice = lock(&self.shared.notice);
            let matches = notice.kind == Some(kind);
            if matches {
                *notice = Notice::default();
            }
            matches
        };
        if kind == ToastNoticeKind::TypingHint {
            let today = today();
            let mut persisted = lock(&self.shared.persisted);
            record_hint_dismissed(&mut persisted.typing_hint, &today);
            if let Err(err) = save_state(&self.shared.state_path, &persisted) {
                tracing::warn!(error = %err, "Typing hint counters could not be saved");
            }
        }
        tracing::debug!(kind = ?kind, was_showing, "Toast notice dismissed");
    }

    /// Stops the learning thread. Returns `false` when it did not stop in time.
    pub fn shutdown(&self) -> bool {
        self.running.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Message::Stop);
        let thread = match self.thread.lock() {
            Ok(mut guard) => guard.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        let Some(thread) = thread else {
            return true;
        };
        let (done_tx, done_rx) = crossbeam_channel::bounded::<()>(1);
        std::thread::spawn(move || {
            let _ = thread.join();
            let _ = done_tx.send(());
        });
        let stopped = done_rx.recv_timeout(SHUTDOWN_TIMEOUT).is_ok();
        if !stopped {
            tracing::error!(
                thread = LEARNING_THREAD_NAME,
                "Learning thread did not stop before the exit time bound"
            );
        }
        stopped
    }

    fn send(&self, message: Message) {
        if self.running.load(Ordering::SeqCst) {
            let _ = self.tx.send(message);
        }
    }

    fn is_observing(&self) -> bool {
        self.shared.observing.load(Ordering::SeqCst)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Current time in milliseconds since the Unix epoch.
pub fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Local calendar date of today, `YYYY-MM-DD`.
pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// Reads the persisted data. A missing file gives the defaults; a damaged
/// file is logged and also gives the defaults, so one bad write cannot stop
/// the application from starting.
pub fn load_state(path: &Path) -> LearningState {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return LearningState::default(),
        Err(err) => {
            tracing::warn!(error = %err, "Learning data could not be read; starting with defaults");
            return LearningState::default();
        }
    };
    match serde_json::from_str(&text) {
        Ok(state) => state,
        Err(err) => {
            tracing::warn!(error = %err, "Learning data is not valid; starting with defaults");
            LearningState::default()
        }
    }
}

/// Writes the persisted data through a temporary file, so an interrupted
/// write leaves the previous content in place.
pub fn save_state(path: &Path, state: &LearningState) -> io::Result<()> {
    let text = serde_json::to_string_pretty(state)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}

/// `true` when a plain key press enters text into the focused control: no
/// CTRL, ALT or WIN key held, no auto-repeat. Shift is allowed.
pub fn is_plain_typing_key(event: &ObservedInput) -> bool {
    matches!(
        event,
        ObservedInput::KeyDown {
            is_repeat: false,
            ctrl: false,
            alt: false,
            win: false,
            is_typing_key: true,
            ..
        }
    )
}

/// `true` for input that can change the text of a control after a paste: a
/// typing key (which includes Backspace and Delete), Ctrl+Z, or a mouse
/// click. Keys held with ALT or WIN and auto-repeats do not count.
pub fn is_edit_input(event: &ObservedInput) -> bool {
    match *event {
        ObservedInput::KeyDown {
            vk,
            is_repeat,
            ctrl,
            alt,
            win,
            is_typing_key,
            ..
        } => {
            if is_repeat || alt || win {
                return false;
            }
            if ctrl {
                return vk == VK_Z.0;
            }
            is_typing_key
        }
        ObservedInput::MouseClick { .. } => true,
        ObservedInput::KeyUp { .. } => false,
    }
}

/// Whether the learning features may work: no dictation session, no hotkey
/// capture and no onboarding is running.
pub fn gates_open(dictation_busy: bool, hotkey_capturing: bool, onboarding_active: bool) -> bool {
    !(dictation_busy || hotkey_capturing || onboarding_active)
}

/// Text of the first binding of the dictate hotkey as shown in the settings,
/// or `None` when the action has no binding.
pub fn dictate_hotkey_label(bindings: &[Vec<String>], lang: UiLanguage) -> Option<String> {
    bindings
        .iter()
        .find(|binding| !binding.is_empty())
        .map(|binding| format_binding(binding, lang))
}

/// Reads the two feature switches without cloning the other settings.
fn feature_settings(state: &AppState) -> (bool, bool) {
    let (typing_hint_enabled, auto_learn_hot_words) = match state.settings.read() {
        Ok(guard) => (guard.typing_hint_enabled, guard.auto_learn_hot_words),
        Err(poisoned) => {
            let guard = poisoned.into_inner();
            (guard.typing_hint_enabled, guard.auto_learn_hot_words)
        }
    };
    (typing_hint_enabled, auto_learn_hot_words)
}

/// Every condition of the typing hint, evaluated now: the feature switch,
/// no session that must not be disturbed, no notice on screen and the day
/// limits. A hint is never shown while an earlier one is on screen, so the
/// user is not interrupted twice.
fn hint_allowed(shared: &Shared, state: &AppState) -> bool {
    let persisted = lock(&shared.persisted);
    may_show_hint(
        &persisted.typing_hint,
        &today(),
        &HintGate {
            enabled: true,
            dictation_busy: state.dictation.is_busy(),
            hotkey_capturing: state.is_hotkey_capturing(),
            onboarding_active: state.is_onboarding_active(),
            notice_showing: shared.notice_is_showing(),
            last_dictation_started_ms: persisted.last_dictation_started_ms,
            now_ms: Utc::now().timestamp_millis(),
        },
    )
}

/// Reads the focused control for the learning engine. Runs on the learning
/// thread; the UI Automation calls have a time bound and are skipped when
/// the control does not answer.
fn run_probe(kind: ProbeKind) -> Option<FocusProbe> {
    let identity = uia::probe_focused_identity(FOCUS_PROBE_TIMEOUT, kind == ProbeKind::Text);
    let window = foreground::current_foreground_root_handle()?;
    Some(FocusProbe {
        window,
        control: identity.runtime_id.as_deref().map(uia::runtime_id_key),
        editable: identity.editability == TargetEditability::Editable,
        text: identity.text,
    })
}

/// Learns the words the user added after a paste and shows the notice.
fn learn_words(db: &Database, candidates: Vec<String>) -> Option<Vec<HotWord>> {
    let existing = match db.all_hot_words() {
        Ok(words) => words,
        Err(err) => {
            tracing::warn!(error = %err, "Dictionary could not be read for automatic learning");
            return None;
        }
    };
    let words: Vec<String> = candidates
        .into_iter()
        .filter(|candidate| {
            !existing
                .iter()
                .any(|word| word.eq_ignore_ascii_case(candidate))
        })
        .collect();
    if words.is_empty() {
        return None;
    }
    match db.add_auto_hot_words(&words) {
        Ok(added) if added.is_empty() => None,
        Ok(added) => {
            tracing::info!(
                count = added.len(),
                "Words added to the dictionary by automatic learning"
            );
            Some(added)
        }
        Err(err) => {
            tracing::error!(error = %err, "Automatically learned words could not be saved");
            None
        }
    }
}

/// The learning thread: one engine, fed by messages and a timer.
struct Session<'a> {
    app: &'a AppHandle<Wry>,
    shared: &'a Shared,
    engine: LearningEngine,
}

impl Session<'_> {
    /// Handles one message; returns `false` when the thread should stop.
    fn handle(&mut self, message: Message) -> bool {
        match message {
            Message::Stop => return false,
            Message::Input(event) => self.on_input(&event),
            Message::Pasted(record) => self.on_paste(&record),
            Message::Wake => self.on_wake(),
        }
        self.sync();
        true
    }

    fn on_input(&mut self, event: &ObservedInput) {
        let plain_typing = is_plain_typing_key(event);
        let edit = is_edit_input(event);
        let observing = self.engine.is_observing_paste();
        if !plain_typing && !observing {
            return;
        }

        let state = self.app.state::<AppState>();
        let (hint_enabled, learn_enabled) = feature_settings(&state);
        let gates_open = gates_open(
            state.dictation.is_busy(),
            state.is_hotkey_capturing(),
            state.is_onboarding_active(),
        );
        let now = unix_now_ms();
        let window = foreground::current_foreground_root_handle();
        let shared = self.shared;

        let mut actions = Actions::default();
        if edit || observing {
            if learn_enabled && gates_open {
                actions = self.engine.on_input(now, window.as_deref(), edit);
            } else {
                self.engine.cancel();
            }
        }
        if plain_typing {
            let result = self.engine.on_typing_key(now, window.as_deref(), || {
                hint_enabled && gates_open && hint_allowed(shared, &state)
            });
            actions.typing_hint = result.typing_hint;
            if result.probe.is_some() {
                actions.probe = result.probe;
            }
            if !result.learn.is_empty() {
                actions.learn = result.learn;
            }
        }
        self.apply(actions);
    }

    fn on_paste(&mut self, record: &PasteRecord) {
        let state = self.app.state::<AppState>();
        let (_, learn_enabled) = feature_settings(&state);
        let allowed = learn_enabled
            && gates_open(
                state.dictation.is_busy(),
                state.is_hotkey_capturing(),
                state.is_onboarding_active(),
            );
        let actions = if allowed {
            self.engine.on_paste(record, unix_now_ms())
        } else {
            self.engine.cancel();
            Actions::default()
        };
        self.apply(actions);
    }

    fn on_wake(&mut self) {
        let started = self.shared.last_dictation_started_ms.load(Ordering::SeqCst);
        if started > 0 {
            let mut persisted = lock(&self.shared.persisted);
            if persisted.last_dictation_started_ms != Some(started) {
                persisted.last_dictation_started_ms = Some(started);
                if let Err(err) = save_state(&self.shared.state_path, &persisted) {
                    tracing::warn!(error = %err, "Learning data could not be saved");
                }
            }
        }
        if self.engine.is_observing_paste() {
            let state = self.app.state::<AppState>();
            let (_, learn_enabled) = feature_settings(&state);
            if !learn_enabled
                || !gates_open(
                    state.dictation.is_busy(),
                    state.is_hotkey_capturing(),
                    state.is_onboarding_active(),
                )
            {
                self.engine.cancel();
            }
        }
    }

    /// Timer step: observation deadlines.
    fn tick(&mut self) {
        let actions = self.engine.advance(unix_now_ms());
        self.apply(actions);
        self.sync();
    }

    /// Runs what one engine step asked for.
    fn apply(&mut self, actions: Actions) {
        if actions.typing_hint {
            self.show_typing_hint();
        }
        if !actions.learn.is_empty() {
            let state = self.app.state::<AppState>();
            let (_, learn_enabled) = feature_settings(&state);
            let allowed = learn_enabled
                && gates_open(
                    state.dictation.is_busy(),
                    state.is_hotkey_capturing(),
                    state.is_onboarding_active(),
                )
                // The notice belongs to the addition: without it the user
                // could not undo, so the words are not added.
                && !self.shared.notice_is_showing();
            if allowed {
                let added = learn_words(&state.db, actions.learn);
                if let Some(added) = added {
                    let payload = ToastNoticeShowPayload::HotWord {
                        words: added
                            .iter()
                            .map(|word| HotWordToastItem {
                                id: word.id.clone(),
                                word: word.word.clone(),
                            })
                            .collect(),
                        duration_ms: TOAST_DURATION_MS,
                    };
                    self.show_notice(
                        ToastNoticeKind::HotWord,
                        &payload,
                        TOAST_DURATION_MS + NOTICE_HIDE_MARGIN_MS,
                    );
                }
            }
        }
        if let Some(kind) = actions.probe {
            if let Some(probe) = run_probe(kind) {
                let mut next = self.engine.on_focus_probe(probe, unix_now_ms());
                // A probe result never asks for another probe.
                next.probe = None;
                self.apply(next);
            }
        }
    }

    fn show_typing_hint(&mut self) {
        let state = self.app.state::<AppState>();
        let settings = state.settings_snapshot();
        let Some(hotkey) = dictate_hotkey_label(&settings.hotkeys.dictate, settings.ui_language)
        else {
            return;
        };
        let today = today();
        let now_ms = Utc::now().timestamp_millis();
        let mut persisted = lock(&self.shared.persisted);
        let gate = HintGate {
            enabled: settings.typing_hint_enabled,
            dictation_busy: state.dictation.is_busy(),
            hotkey_capturing: state.is_hotkey_capturing(),
            onboarding_active: state.is_onboarding_active(),
            notice_showing: self.shared.notice_is_showing(),
            last_dictation_started_ms: persisted.last_dictation_started_ms,
            now_ms,
        };
        if !may_show_hint(&persisted.typing_hint, &today, &gate) {
            return;
        }
        record_hint_shown(&mut persisted.typing_hint, &today);
        if let Err(err) = save_state(&self.shared.state_path, &persisted) {
            tracing::warn!(error = %err, "Typing hint counters could not be saved");
        }
        drop(persisted);

        let payload = ToastNoticeShowPayload::TypingHint {
            hotkey,
            dismissible: true,
        };
        tracing::info!("Showing the typing hint");
        self.show_notice(
            ToastNoticeKind::TypingHint,
            &payload,
            TYPING_HINT_SAFETY_HIDE_MS,
        );
    }

    fn show_notice(
        &self,
        kind: ToastNoticeKind,
        payload: &ToastNoticeShowPayload,
        hide_after_ms: u64,
    ) {
        match windows::show_toast_notice_window(self.app, payload) {
            Ok(()) => {
                *lock(&self.shared.notice) = Notice {
                    kind: Some(kind),
                    hide_at_ms: Some(unix_now_ms().saturating_add(hide_after_ms)),
                };
            }
            Err(err) => {
                tracing::warn!(error = %err, kind = ?kind, "Toast notice window could not be shown");
            }
        }
    }

    fn hide_notice_if_due(&self, now: u64) {
        let due = {
            let mut notice = lock(&self.shared.notice);
            let due = matches!((notice.kind, notice.hide_at_ms), (Some(_), Some(at)) if now >= at);
            if due {
                *notice = Notice::default();
            }
            due
        };
        if due {
            if let Err(err) = windows::hide_toast_notice_window(self.app) {
                tracing::warn!(error = %err, "Toast notice window could not be hidden");
            }
        }
    }

    /// Milliseconds until the backend has to hide the notice.
    fn notice_deadline(&self, now: u64) -> Option<u64> {
        let notice = lock(&self.shared.notice);
        Some(notice.hide_at_ms?.saturating_sub(now))
    }

    /// Publishes whether a paste is observed, for the input adapter.
    fn sync(&self) {
        self.shared
            .observing
            .store(self.engine.is_observing_paste(), Ordering::SeqCst);
    }
}

fn run(app: AppHandle<Wry>, rx: Receiver<Message>, shared: Arc<Shared>) {
    let mut session = Session {
        app: &app,
        shared: &shared,
        engine: LearningEngine::new(),
    };
    loop {
        let now = unix_now_ms();
        session.hide_notice_if_due(now);
        let wake = match (
            session.engine.next_wake_ms(now),
            session.notice_deadline(now),
        ) {
            (None, None) => None,
            (first, second) => Some(first.into_iter().chain(second).min().unwrap_or(0)),
        };
        let keep_running = match wake {
            Some(ms) => match rx.recv_timeout(Duration::from_millis(ms.max(1))) {
                Ok(message) => session.handle(message),
                Err(RecvTimeoutError::Timeout) => {
                    session.tick();
                    true
                }
                Err(RecvTimeoutError::Disconnected) => false,
            },
            None => match rx.recv() {
                Ok(message) => session.handle(message),
                Err(_) => false,
            },
        };
        if !keep_running {
            break;
        }
    }
}

/// Starts the learning thread. `state_path` is the file with the data kept
/// between application runs (`STATE_FILE_NAME` in the application data
/// directory).
pub fn start(app: &AppHandle<Wry>, state_path: PathBuf) -> Arc<LearningHandle> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let persisted = load_state(&state_path);
    let last_dictation_started_ms = persisted.last_dictation_started_ms.unwrap_or(0);
    let shared = Arc::new(Shared {
        state_path,
        persisted: Mutex::new(persisted),
        notice: Mutex::new(Notice::default()),
        last_dictation_started_ms: AtomicI64::new(last_dictation_started_ms),
        observing: AtomicBool::new(false),
    });

    let spawned = thread::Builder::new()
        .name(LEARNING_THREAD_NAME.into())
        .spawn({
            let app = app.clone();
            let shared = Arc::clone(&shared);
            move || run(app, rx, shared)
        });
    let (running, thread) = match spawned {
        Ok(thread) => (true, Some(thread)),
        Err(err) => {
            tracing::error!(error = %err, "Learning thread could not be started");
            (false, None)
        }
    };
    Arc::new(LearningHandle {
        tx,
        shared,
        running: AtomicBool::new(running),
        thread: Mutex::new(thread),
    })
}

/// Adapter for the input hook. Called on the hotkey worker thread; it only
/// queues the event, and leaves out what cannot matter.
struct LearningObserver(Arc<LearningHandle>);

impl InputObserver for LearningObserver {
    fn on_input(&self, event: ObservedInput) {
        // Key releases only matter while a paste is observed.
        if matches!(event, ObservedInput::KeyUp { .. }) && !self.0.is_observing() {
            return;
        }
        self.0.send(Message::Input(event));
    }
}

/// Adapter for the paste worker. Called on the paste worker thread; it only
/// queues the record.
struct LearningPasteListener(Arc<LearningHandle>);

impl PasteListener for LearningPasteListener {
    fn text_pasted(&self, record: PasteRecord) {
        self.0.send(Message::Pasted(record));
    }
}

/// Notifier that keeps the start time of the most recent dictation for the
/// typing hint and passes every call on to the window notifier.
struct LearningNotifier {
    inner: TauriNotifier<Wry>,
    handle: Arc<LearningHandle>,
}

impl DictationNotifier for LearningNotifier {
    fn emit_state(&self, snapshot: &DictationState) {
        if let Some(started_at) = snapshot.started_at {
            // The coordinator resets the time to `None` when the session
            // ends, so the latest value seen is the one to keep.
            let prev = self
                .handle
                .shared
                .last_dictation_started_ms
                .fetch_max(started_at, Ordering::SeqCst);
            if started_at > prev {
                self.handle.send(Message::Wake);
            }
        }
        self.inner.emit_state(snapshot);
    }

    fn show_recorder(&self) {
        self.inner.show_recorder();
    }
}

/// Input observer that feeds the learning thread.
pub fn input_observer(handle: &Arc<LearningHandle>) -> Arc<dyn InputObserver> {
    Arc::new(LearningObserver(Arc::clone(handle)))
}

/// Paste listener that feeds the learning thread.
pub fn paste_listener(handle: &Arc<LearningHandle>) -> Arc<dyn PasteListener> {
    Arc::new(LearningPasteListener(Arc::clone(handle)))
}

/// Dictation notifier for the coordinator: the window notifier plus the
/// bookkeeping of the typing hint.
pub fn notifier(
    handle: &Arc<LearningHandle>,
    inner: TauriNotifier<Wry>,
) -> Arc<dyn DictationNotifier> {
    Arc::new(LearningNotifier {
        inner,
        handle: Arc::clone(handle),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::create_test_temp_dir;
    use crate::types::{HotWordSource, HotkeyConfig, EVENT_TOAST_NOTICE_SHOW};
    use crate::win32::hotkey::MouseButton;
    use ::windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DELETE};

    const Z: u16 = 0x5A;
    const A: u16 = 0x41;

    /// A key press with the given modifiers; a typing key unless
    /// `is_repeat`, `ctrl`, `alt`, `win`, `is_typing_key` say otherwise.
    fn key_down(vk: u16) -> ObservedInput {
        key(vk, false, false, false, false, false, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn key(
        vk: u16,
        is_repeat: bool,
        ctrl: bool,
        alt: bool,
        win: bool,
        _shift: bool,
        is_typing_key: bool,
    ) -> ObservedInput {
        ObservedInput::KeyDown {
            vk,
            is_repeat,
            ctrl,
            alt,
            shift: _shift,
            win,
            is_typing_key,
            timestamp_ms: 0,
        }
    }

    fn non_typing(vk: u16) -> ObservedInput {
        key(vk, false, false, false, false, false, false)
    }

    #[test]
    fn plain_typing_keys_have_no_ctrl_alt_or_win_and_are_not_repeats() {
        assert!(is_plain_typing_key(&key_down(A)));
        assert!(is_plain_typing_key(&key(
            A, false, false, false, false, true, true
        )));
        assert!(is_plain_typing_key(&key_down(VK_BACK.0)));
        assert!(!is_plain_typing_key(&non_typing(0x10)));
        assert!(!is_plain_typing_key(&key(
            A, true, false, false, false, false, true
        )));
        assert!(!is_plain_typing_key(&key(
            A, false, true, false, false, false, true
        )));
        assert!(!is_plain_typing_key(&key(
            A, false, false, true, false, false, true
        )));
        assert!(!is_plain_typing_key(&key(
            A, false, false, false, true, false, true
        )));
        assert!(!is_plain_typing_key(&ObservedInput::KeyUp {
            vk: A,
            timestamp_ms: 0
        }));
        assert!(!is_plain_typing_key(&ObservedInput::MouseClick {
            button: MouseButton::Left,
            timestamp_ms: 0
        }));
    }

    #[test]
    fn edit_inputs_are_typing_keys_ctrl_z_and_mouse_clicks() {
        assert!(is_edit_input(&key_down(A)));
        assert!(is_edit_input(&key_down(VK_DELETE.0)));
        assert!(is_edit_input(&key(
            Z, false, true, false, false, false, false
        )));
        assert!(is_edit_input(&ObservedInput::MouseClick {
            button: MouseButton::Right,
            timestamp_ms: 0
        }));
        // Ctrl with another key (shortcuts such as Ctrl+C), ALT or WIN held,
        // auto-repeat, key releases and non-typing keys do not edit text.
        assert!(!is_edit_input(&key(
            A, false, true, false, false, false, true
        )));
        assert!(!is_edit_input(&key(
            Z, false, false, true, false, false, false
        )));
        assert!(!is_edit_input(&key(
            Z, false, true, false, true, false, false
        )));
        assert!(!is_edit_input(&key(
            A, true, false, false, false, false, true
        )));
        assert!(!is_edit_input(&ObservedInput::KeyUp {
            vk: A,
            timestamp_ms: 0
        }));
        assert!(!is_edit_input(&non_typing(0x10)));
    }

    #[test]
    fn the_learning_gates_close_for_dictation_capture_and_onboarding() {
        assert!(gates_open(false, false, false));
        assert!(!gates_open(true, false, false));
        assert!(!gates_open(false, true, false));
        assert!(!gates_open(false, false, true));
        assert!(!gates_open(true, true, true));
    }

    #[test]
    fn the_hotkey_label_is_the_first_dictate_binding_in_the_interface_language() {
        let bindings = vec![
            vec![],
            vec!["ctrl".to_string(), "alt".to_string(), "d".to_string()],
        ];
        assert_eq!(
            dictate_hotkey_label(&bindings, UiLanguage::Zh).as_deref(),
            Some(format_binding(&bindings[1], UiLanguage::Zh).as_str())
        );
        assert!(!format_binding(&bindings[1], UiLanguage::Zh).is_empty());
        assert_eq!(dictate_hotkey_label(&[], UiLanguage::En), None);
        assert_eq!(dictate_hotkey_label(&[vec![]], UiLanguage::En), None);
        assert_eq!(
            dictate_hotkey_label(&HotkeyConfig::default().dictate, UiLanguage::Zh).is_some(),
            !HotkeyConfig::default().dictate.is_empty()
        );
    }

    #[test]
    fn state_is_kept_between_runs_and_survives_a_damaged_file() {
        let dir = create_test_temp_dir("voicedictation_learning_state");
        let path = dir.join(STATE_FILE_NAME);

        assert_eq!(load_state(&path), LearningState::default());

        let state = LearningState {
            last_dictation_started_ms: Some(1_700_000_000_000),
            typing_hint: typing_hint::TypingHintState {
                day: Some("2026-12-12".into()),
                shown: 2,
                dismissed: true,
            },
        };
        save_state(&path, &state).expect("save");
        assert_eq!(load_state(&path), state);
        assert!(!dir.join("learning_state.json.tmp").exists());

        fs::write(&path, "{ not json").expect("damage");
        assert_eq!(load_state(&path), LearningState::default());

        fs::write(&path, "{\"typingHint\":{\"shown\":1}}").expect("partial");
        let partial = load_state(&path);
        assert_eq!(partial.last_dictation_started_ms, None);
        assert_eq!(partial.typing_hint.shown, 1);
        assert!(!partial.typing_hint.dismissed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_payloads_have_the_shape_of_the_contract() {
        let hint = ToastNoticeShowPayload::TypingHint {
            hotkey: "右Alt".into(),
            dismissible: true,
        };
        assert_eq!(
            serde_json::to_string(&hint).expect("json"),
            "{\"kind\":\"typingHint\",\"hotkey\":\"右Alt\",\"dismissible\":true}"
        );
        let words = ToastNoticeShowPayload::HotWord {
            words: vec![HotWordToastItem {
                id: "id-1".into(),
                word: "闽南语".into(),
            }],
            duration_ms: TOAST_DURATION_MS,
        };
        assert_eq!(
            serde_json::to_string(&words).expect("json"),
            "{\"kind\":\"hotWord\",\"words\":[{\"id\":\"id-1\",\"word\":\"闽南语\"}],\"durationMs\":3000}"
        );
        assert_eq!(EVENT_TOAST_NOTICE_SHOW, "toast-notice:show");
    }

    #[test]
    fn a_dismissed_typing_hint_is_not_shown_again_that_day() {
        let dir = create_test_temp_dir("voicedictation_learning_dismiss");
        let state_path = dir.join(STATE_FILE_NAME);
        let shared = Arc::new(Shared {
            state_path: state_path.clone(),
            persisted: Mutex::new(LearningState::default()),
            notice: Mutex::new(Notice {
                kind: Some(ToastNoticeKind::TypingHint),
                hide_at_ms: Some(1),
            }),
            last_dictation_started_ms: AtomicI64::new(0),
            observing: AtomicBool::new(false),
        });
        let (tx, rx) = crossbeam_channel::unbounded();
        drop(rx);
        let handle = LearningHandle {
            tx,
            shared,
            running: AtomicBool::new(false),
            thread: Mutex::new(None),
        };
        handle.dismiss(ToastNoticeKind::TypingHint);
        assert!(!handle.shared.notice_is_showing());
        let saved = load_state(&state_path);
        assert_eq!(saved.typing_hint.day.as_deref(), Some(today().as_str()));
        assert!(saved.typing_hint.dismissed);
        // Dismissing another kind leaves the day counter alone.
        handle.dismiss(ToastNoticeKind::HotWord);
        assert_eq!(load_state(&state_path), saved);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_handle_without_a_thread_ignores_messages() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let handle = LearningHandle {
            tx,
            shared: Arc::new(Shared {
                state_path: PathBuf::new(),
                persisted: Mutex::new(LearningState::default()),
                notice: Mutex::new(Notice::default()),
                last_dictation_started_ms: AtomicI64::new(0),
                observing: AtomicBool::new(false),
            }),
            running: AtomicBool::new(false),
            thread: Mutex::new(None),
        };
        handle.send(Message::Wake);
        assert!(handle.shutdown());
        assert!(!handle.is_observing());
    }

    #[test]
    fn learned_words_are_added_with_the_auto_source_and_existing_words_are_skipped() {
        let db = Database::open_in_memory().expect("db");
        db.add_hot_words(&["上海".into()], HotWordSource::Manual)
            .expect("seed");

        let none = learn_words(&db, vec!["上海".into()]);
        assert!(none.is_none());

        let added = learn_words(&db, vec!["上海".into(), "闽南语".into()]).expect("added");
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].word, "闽南语");
        assert_eq!(added[0].source, HotWordSource::Auto);
        let words = db.all_hot_words().expect("list");
        assert!(words.contains(&"闽南语".to_string()));
    }

    #[test]
    fn the_thread_name_and_the_notice_constants_are_stable() {
        assert_eq!(LEARNING_THREAD_NAME, "vd-learning");
        assert_eq!(STATE_FILE_NAME, "learning_state.json");
        assert_eq!(TOAST_DURATION_MS, 3_000);
        const {
            assert!(NOTICE_HIDE_MARGIN_MS > 0);
            assert!(TYPING_HINT_SAFETY_HIDE_MS > TOAST_DURATION_MS);
        }
    }
}

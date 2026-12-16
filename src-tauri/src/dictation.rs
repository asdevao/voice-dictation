//! Dictation state machine coordinator (`docs/design/architecture.md` §5).
//!
//! One [`DictationCoordinator`] is owned by `AppState`. Every session runs as a
//! detached task that owns the audio source, the streaming ASR link and the
//! post-processing pipeline, while the `start` / `stop` / `cancel` entry points
//! only flip atomic flags and return immediately, so commands and tray callbacks
//! never block on the network.
//!
//! Audio frames captured before the WebSocket handshake completes are queued
//! (bounded, 12 s by default) and flushed in order as soon as the link is up, so
//! the first words of a session are never lost. Frames sent since the last final
//! result are retained for a reconnect replay.

use std::collections::VecDeque;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use chrono::Utc;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::mpsc;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::time::Instant;
use uuid::Uuid;

use crate::asr::dotc::DotcStreamAsr;
use crate::asr::{
    AsrError, AsrEvent, AsrEventSender, AsrProvider, AsrSession, AsrTranscriptAccumulator,
};
use crate::audio::capture::{
    start_capture, CaptureEvent, CaptureHandle, CaptureParams, MicTestController, MicTestEmitter,
    StoppedInfo,
};
use crate::audio::devices::DeviceError;
use crate::audio::resampler::{PcmFrame, FRAME_SAMPLES};
use crate::audio::sounds::{play_cue, SoundCue};
use crate::audio::{FRAME_BYTES, TARGET_SAMPLE_RATE};
use crate::db::history::HistoryRetryUpdate;
use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::platform::{
    AudioMuter, NoopAudioMuter, NoopPasteSink, PasteSink, TargetSnapshot,
    PASTE_CODE_NOT_SUPPORTED_YET,
};
use crate::processor::llm::LlmClient;
use crate::processor::rules::apply_punctuation_mode;
use crate::processor::LlmError;
use crate::state::AppState;
use crate::types::{
    AsrConfig, ConnectionDiagnostics, DictationHints, DictationPhase, DictationResult,
    DictationResultKind, DictationSource, DictationState, FeedbackLevel, FeedbackNotice,
    HistoryItem, HistoryRetention, HistoryStatus, LlmConfig, Mode, NewHistoryRecord, PasteResult,
    PasteStatus, Settings, StartDictationReq,
};

/* -------------------------------------------------------------------------- */
/* Constants                                                                  */
/* -------------------------------------------------------------------------- */

/// Error code returned when another dictation session is already running.
pub const ERROR_BUSY: &str = "dictationBusy";

/// Frame level from which on a frame counts as voice activity.
const VOICE_LEVEL: f32 = 0.05;
/// Display gain applied to the normalized frame level before it reaches the UI.
const LEVEL_GAIN: f32 = 4.0;
/// A window of audio is "too quiet" when its peak stays below this level
/// (RMS 0.004, about −48 dBFS). The first version used 0.02 (−59 dBFS), which
/// is below the noise floor of an ordinary notebook microphone (about −52 dBFS
/// on the test machine), so the recorder never showed the quiet hint there.
/// Quiet speech still stays above this level; only a lower value was ever
/// reached by silence.
const QUIET_LEVEL: f32 = 0.20;
const QUIET_WINDOW: Duration = Duration::from_secs(3);
const QUIET_AFTER: Duration = Duration::from_secs(5);
/// Time the capture source gets to report `Stopped` after a cancel.
const CANCEL_DRAIN_LIMIT: Duration = Duration::from_secs(1);
/// Time an ASR session gets to acknowledge `abort()`.
const ABORT_TIMEOUT: Duration = Duration::from_millis(500);
/// Quiet time after the last final result that ends a file re-recognition.
const FILE_FINAL_QUIET: Duration = Duration::from_millis(500);
const FILE_FINAL_WAIT_MS: u64 = 3_000;
/// Upper bound for the extra recognition time of long files (`duration / 5`).
const FILE_FINAL_EXTRA_CAP_MS: u64 = 25_000;
/// Largest recording accepted for re-recognition (10 minutes of 16 kHz PCM plus margin).
const FILE_MAX_BYTES: u64 = 40 * 1024 * 1024;

/* -------------------------------------------------------------------------- */
/* Test seams                                                                 */
/* -------------------------------------------------------------------------- */

/// Source of [`CaptureEvent`]s for one session (real capture or a test double).
#[async_trait]
pub trait AudioSource: Send {
    /// Next capture event, or `None` when the capture channel closed.
    async fn recv(&mut self) -> Option<CaptureEvent>;
    /// Requests a clean stop; the source reports `CaptureEvent::Stopped` afterwards.
    fn stop(&self);
}

/// Real capture source backed by [`start_capture`].
pub struct CaptureSource {
    handle: CaptureHandle,
}

#[async_trait]
impl AudioSource for CaptureSource {
    async fn recv(&mut self) -> Option<CaptureEvent> {
        self.handle.events().recv().await
    }

    fn stop(&self) {
        self.handle.stop();
    }
}

/// Opens an audio source for a session (so tests can replace the microphone).
#[async_trait]
pub trait AudioStarter: Send + Sync {
    async fn start(&self, params: CaptureParams) -> Result<Box<dyn AudioSource>, DeviceError>;
}

/// Real audio starter: `start_capture` blocks until the stream is open, so it
/// runs on the blocking thread pool.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealAudioStarter;

#[async_trait]
impl AudioStarter for RealAudioStarter {
    async fn start(&self, params: CaptureParams) -> Result<Box<dyn AudioSource>, DeviceError> {
        let started = tokio::task::spawn_blocking(move || start_capture(params))
            .await
            .map_err(|err| DeviceError::Backend(format!("Audio start task failed: {err}")))?;
        Ok(Box::new(CaptureSource { handle: started? }))
    }
}

/// Text post-processing backend (so tests never call a real LLM endpoint).
#[async_trait]
pub trait LlmRunner: Send + Sync {
    async fn polish(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError>;

    async fn translate(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        target_language: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError>;
}

#[async_trait]
impl LlmRunner for LlmClient {
    async fn polish(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError> {
        LlmClient::polish(self, config, raw_text, hot_words, context).await
    }

    async fn translate(
        &self,
        config: &LlmConfig,
        raw_text: &str,
        target_language: &str,
        hot_words: &[String],
        context: Option<&str>,
    ) -> Result<String, LlmError> {
        LlmClient::translate(self, config, raw_text, target_language, hot_words, context).await
    }
}

/// Where the coordinator reports state changes and recorder visibility.
pub trait DictationNotifier: Send + Sync {
    fn emit_state(&self, snapshot: &DictationState);
    fn show_recorder(&self);
}

/// Production notifier: `dictation:state` goes to the `recorder` and `main`
/// windows only (`architecture.md` §3).
pub struct TauriNotifier<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> DictationNotifier for TauriNotifier<R> {
    fn emit_state(&self, snapshot: &DictationState) {
        crate::windows::emit_dictation_state(&self.0, snapshot);
    }

    fn show_recorder(&self) {
        if let Err(err) = crate::windows::show_recorder_window(&self.0) {
            tracing::warn!(error = %err, "Recorder window could not be shown");
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Runtime helpers                                                            */
/* -------------------------------------------------------------------------- */

/// Spawns a session task on the current tokio runtime, or on the Tauri runtime
/// when called from a thread without one (for example a tray callback).
fn spawn_detached<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(future);
        }
        Err(_) => {
            tauri::async_runtime::spawn(future);
        }
    }
}

/// Runs blocking work (SQLite, file system) off the async worker threads.
async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    // Both runtime handles report a panic or cancellation with their own
    // error type; the caller only needs a readable message.
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle
            .spawn_blocking(task)
            .await
            .map_err(|err| format!("Blocking task panicked or was cancelled: {err}")),
        Err(_) => tauri::async_runtime::spawn_blocking(task)
            .await
            .map_err(|err| format!("Blocking task panicked or was cancelled: {err}")),
    }
}

/// Builds a feedback notice; `code` selects the frontend copy in
/// `recorder.feedback.*`.
fn notice(code: &str, level: FeedbackLevel, auto_hide_ms: u64) -> FeedbackNotice {
    FeedbackNotice {
        code: code.to_string(),
        level,
        auto_hide_ms,
    }
}

/// Reads a cloned value out of a cell, recovering from a poisoned lock.
fn read_cell<T: Clone>(cell: &RwLock<T>) -> T {
    match cell.read() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

fn write_cell<T>(cell: &RwLock<T>, value: T) {
    match cell.write() {
        Ok(mut guard) => *guard = value,
        Err(poisoned) => *poisoned.into_inner() = value,
    }
}

/// Restores muted audio exactly once, even when the session panics.
struct MuteGuard {
    muter: Arc<dyn AudioMuter>,
    muted: bool,
}

impl MuteGuard {
    fn new(muter: Arc<dyn AudioMuter>, enabled: bool) -> Self {
        let muted = enabled
            && match muter.mute_others() {
                Ok(()) => true,
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Other applications' audio could not be muted; continuing unmuted"
                    );
                    false
                }
            };
        Self { muter, muted }
    }

    fn restore(&mut self) -> Result<(), String> {
        if self.muted {
            self.muted = false;
            self.muter.restore_all()
        } else {
            Ok(())
        }
    }

    /// Restores the audio now and returns the restore error, if any.
    fn disarm(mut self) -> Option<String> {
        self.restore().err()
    }
}

impl Drop for MuteGuard {
    fn drop(&mut self) {
        if let Err(err) = self.restore() {
            tracing::warn!(error = %err, "Muted audio sessions could not be restored");
        }
    }
}

fn asr_configured(config: &AsrConfig) -> bool {
    !config.url.trim().is_empty() && !config.user_id.trim().is_empty() && !config.token.is_empty()
}

fn llm_configured(config: &LlmConfig) -> bool {
    !config.base_url.trim().is_empty()
        && !config.api_key.is_empty()
        && (!config.polish_model.trim().is_empty() || !config.translate_model.trim().is_empty())
}

/// Removes a temporary recording; returns `true` when the file existed.
fn remove_recording(path: Option<&Path>) -> bool {
    let Some(path) = path else {
        return false;
    };
    match std::fs::remove_file(path) {
        Ok(()) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "Temporary recording could not be removed"
            );
            false
        }
    }
}

fn character_count(text: &str) -> i64 {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .count() as i64
}

/// Checks the settings a session of `mode` depends on.
fn missing_configuration(settings: &Settings, mode: Mode) -> Option<FeedbackNotice> {
    if !asr_configured(&settings.asr) {
        return Some(notice("notConfigured", FeedbackLevel::ActionRequired, 6000));
    }
    if mode == Mode::Translate
        && (settings.target_language.trim().is_empty() || !llm_configured(&settings.llm))
    {
        return Some(notice(
            "llmNotConfigured",
            FeedbackLevel::ActionRequired,
            6000,
        ));
    }
    None
}

/// Recording file of a session, or `None` when recordings are not kept.
fn recording_path(
    paths: &AppPaths,
    session_id: &str,
    retention: HistoryRetention,
) -> Option<PathBuf> {
    (retention != HistoryRetention::Never)
        .then(|| paths.audio_dir.join(format!("{session_id}.wav")))
}

/// Path of a recording as stored in the history table (`audio/<id>.wav`).
fn relative_audio_path(paths: &AppPaths, wav_path: &Path) -> Option<String> {
    let relative = wav_path.strip_prefix(&paths.root_dir).ok()?;
    let text = relative.to_str()?;
    (!text.is_empty()).then(|| text.replace('\\', "/"))
}

/// Removes empty text around a hot word glossary entry.
fn trimmed_context(context: Option<&str>) -> Option<&str> {
    context.map(str::trim).filter(|context| !context.is_empty())
}

/* -------------------------------------------------------------------------- */
/* Limits                                                                     */
/* -------------------------------------------------------------------------- */

/// Timing and capacity limits of one session. The defaults follow `AGENTS.md`
/// (pre-connect buffer ≥ 10 s) and `architecture.md` §5 (10 minute limit).
#[derive(Debug, Clone)]
pub struct SessionLimits {
    /// Frames buffered while the ASR link is still connecting (300 × 40 ms = 12 s).
    pub pre_connect_frames: usize,
    /// Frames kept for a reconnect replay (1500 × 40 ms = 60 s).
    pub replay_frames: usize,
    /// Deadline for one WebSocket connect attempt.
    pub connect_timeout: Duration,
    /// Connect retries after the first failed attempt and after a link loss.
    pub reconnect_attempts: u32,
    /// Backoff before retry `n` (the last entry repeats).
    pub reconnect_backoff: Vec<Duration>,
    /// Elapsed time from which on the recorder shows the countdown hint.
    pub duration_warning_ms: u64,
    /// Session length that triggers an automatic stop (10 minutes).
    pub max_duration_ms: u64,
    /// Time the capture source gets to deliver the resampler tail after a stop.
    pub drain_limit: Duration,
    /// Time waited for final results after `AsrSession::finish`.
    pub final_wait: Duration,
    /// Quiet time after a final result that ends the final wait early.
    pub final_quiet: Duration,
    /// Deadline for one `send_audio` call.
    pub send_timeout: Duration,
    /// Minimum time between two `dictation:state` snapshots (20 Hz).
    pub emit_interval: Duration,
}

impl Default for SessionLimits {
    fn default() -> Self {
        Self {
            pre_connect_frames: 300,
            replay_frames: 1500,
            // Same length as the pre-connect buffer: a slow handshake reports a
            // connection timeout instead of a pre-connect buffer overflow.
            connect_timeout: Duration::from_secs(12),
            reconnect_attempts: 2,
            reconnect_backoff: vec![Duration::from_millis(300), Duration::from_millis(900)],
            duration_warning_ms: 540_000,
            max_duration_ms: 600_000,
            drain_limit: Duration::from_secs(2),
            final_wait: Duration::from_secs(3),
            final_quiet: Duration::from_millis(400),
            send_timeout: Duration::from_secs(2),
            emit_interval: Duration::from_millis(50),
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Coordinator                                                                */
/* -------------------------------------------------------------------------- */

/// Maximum lifetime of an unpromoted warm-up capture before it is auto-closed
/// so the microphone can never stay open after a lost key-up.
const WARMUP_TTL: Duration = Duration::from_secs(5);

enum WarmupPhase {
    Starting,
    Ready(Result<Box<dyn AudioSource>, DeviceError>),
    Taken,
    Cancelled,
}

struct WarmupHandle {
    id: u64,
    session_id: String,
    device_id: Option<String>,
    wav_path: Option<PathBuf>,
    started_at: std::time::Instant,
    state: Mutex<WarmupPhase>,
    notify: Notify,
}

impl WarmupHandle {
    fn new(
        id: u64,
        session_id: String,
        device_id: Option<String>,
        wav_path: Option<PathBuf>,
    ) -> Self {
        Self {
            id,
            session_id,
            device_id,
            wav_path,
            started_at: std::time::Instant::now(),
            state: Mutex::new(WarmupPhase::Starting),
            notify: Notify::new(),
        }
    }

    fn matches(&self, device_id: &Option<String>, wants_wav: bool) -> bool {
        self.device_id == *device_id
            && self.wav_path.is_some() == wants_wav
            && self.started_at.elapsed() < WARMUP_TTL
    }

    fn complete(&self, result: Result<Box<dyn AudioSource>, DeviceError>) {
        let drop_source = {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if matches!(*guard, WarmupPhase::Cancelled | WarmupPhase::Taken) {
                Some(result)
            } else {
                *guard = WarmupPhase::Ready(result);
                None
            }
        };
        self.notify.notify_waiters();
        if let Some(Ok(source)) = drop_source {
            source.stop();
            drop(source);
            remove_recording(self.wav_path.as_deref());
        }
    }

    fn cancel(&self) {
        let ready = {
            let mut guard = match self.state.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            match std::mem::replace(&mut *guard, WarmupPhase::Cancelled) {
                WarmupPhase::Ready(res) => Some(res),
                WarmupPhase::Taken => {
                    *guard = WarmupPhase::Taken;
                    None
                }
                WarmupPhase::Starting | WarmupPhase::Cancelled => None,
            }
        };
        self.notify.notify_waiters();
        if let Some(Ok(source)) = ready {
            source.stop();
            drop(source);
            remove_recording(self.wav_path.as_deref());
        }
    }

    async fn take(&self) -> Option<Result<Box<dyn AudioSource>, DeviceError>> {
        loop {
            let notified = self.notify.notified();
            {
                let mut guard = match self.state.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                match &*guard {
                    WarmupPhase::Starting => {}
                    WarmupPhase::Ready(_) => {
                        if let WarmupPhase::Ready(res) =
                            std::mem::replace(&mut *guard, WarmupPhase::Taken)
                        {
                            return Some(res);
                        }
                        return None;
                    }
                    WarmupPhase::Taken | WarmupPhase::Cancelled => return None,
                }
            }
            notified.await;
        }
    }
}

struct SessionFlags {
    stop: AtomicBool,
    cancel: AtomicBool,
}

struct Active {
    id: String,
    flags: Arc<SessionFlags>,
}

#[derive(Default)]
struct Control {
    active: Option<Active>,
    warmup: Option<Arc<WarmupHandle>>,
}

static NEXT_WARMUP_ID: AtomicU64 = AtomicU64::new(1);

/// Clears `control.active` when the owning task ends (also on panic).
struct ActiveGuard {
    control: Arc<Mutex<Control>>,
    id: Option<String>,
}

impl ActiveGuard {
    fn new(control: Arc<Mutex<Control>>, id: String) -> Self {
        Self {
            control,
            id: Some(id),
        }
    }

    fn release(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        if let Ok(mut control) = self.control.lock() {
            if control
                .active
                .as_ref()
                .is_some_and(|active| active.id == id)
            {
                control.active = None;
            }
        }
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.release();
    }
}

struct CoordinatorInner {
    paths: AppPaths,
    db: Database,
    mic_test: Arc<MicTestController>,
    provider: RwLock<Arc<dyn AsrProvider>>,
    audio: RwLock<Arc<dyn AudioStarter>>,
    llm: RwLock<Arc<dyn LlmRunner>>,
    state: Arc<RwLock<DictationState>>,
    diagnostics: Arc<RwLock<ConnectionDiagnostics>>,
    paste_sink: RwLock<Arc<dyn PasteSink>>,
    audio_muter: RwLock<Arc<dyn AudioMuter>>,
    notifier: RwLock<Option<Arc<dyn DictationNotifier>>>,
    limits: RwLock<SessionLimits>,
    control: Arc<Mutex<Control>>,
}

/// Owns the single dictation session slot and the pipeline wiring.
///
/// Cheap to clone: every clone shares the same coordinator.
#[derive(Clone)]
pub struct DictationCoordinator {
    inner: Arc<CoordinatorInner>,
}

enum Launch {
    Start {
        settings: Settings,
        req: StartDictationReq,
        session: Arc<Active>,
        warmup: Option<Arc<WarmupHandle>>,
    },
    Retry {
        settings: Settings,
        history_id: String,
        session: Arc<Active>,
    },
}

impl DictationCoordinator {
    /// `state` and `diagnostics` are the cells `AppState` exposes to commands.
    pub fn new(
        paths: AppPaths,
        db: Database,
        mic_test: Arc<MicTestController>,
        state: Arc<RwLock<DictationState>>,
        diagnostics: Arc<RwLock<ConnectionDiagnostics>>,
    ) -> Self {
        Self {
            inner: Arc::new(CoordinatorInner {
                paths,
                db,
                mic_test,
                provider: RwLock::new(Arc::new(DotcStreamAsr)),
                audio: RwLock::new(Arc::new(RealAudioStarter)),
                llm: RwLock::new(Arc::new(LlmClient::new())),
                state,
                diagnostics,
                paste_sink: RwLock::new(Arc::new(NoopPasteSink)),
                audio_muter: RwLock::new(Arc::new(NoopAudioMuter)),
                notifier: RwLock::new(None),
                limits: RwLock::new(SessionLimits::default()),
                control: Arc::new(Mutex::new(Control::default())),
            }),
        }
    }

    /* ----------------------------- wiring ------------------------------ */

    /// Replaces the streaming ASR provider (default: `DotcStreamAsr`).
    pub fn set_provider(&self, provider: Arc<dyn AsrProvider>) {
        write_cell(&self.inner.provider, provider);
    }

    /// Replaces the audio capture starter (tests only).
    pub fn set_audio_starter(&self, audio: Arc<dyn AudioStarter>) {
        write_cell(&self.inner.audio, audio);
    }

    /// Replaces the text post-processing backend (tests only).
    pub fn set_llm_runner(&self, llm: Arc<dyn LlmRunner>) {
        write_cell(&self.inner.llm, llm);
    }

    /// Replaces the paste/insertion backend. Rust Lane R2 installs the Win32
    /// implementation here; the default [`NoopPasteSink`] never reports a
    /// successful paste.
    pub fn set_paste_sink(&self, sink: Arc<dyn PasteSink>) {
        write_cell(&self.inner.paste_sink, sink);
    }

    /// Replaces the audio muting backend. Rust Lane R2 installs the Win32
    /// implementation here; the default [`NoopAudioMuter`] does nothing.
    pub fn set_audio_muter(&self, muter: Arc<dyn AudioMuter>) {
        write_cell(&self.inner.audio_muter, muter);
    }

    /// Installs (or removes with `None`) the recorder window notifier.
    pub fn set_notifier(&self, notifier: Option<Arc<dyn DictationNotifier>>) {
        write_cell(&self.inner.notifier, notifier);
    }

    /// Replaces the session limits (tests use short timeouts).
    pub fn set_limits(&self, limits: SessionLimits) {
        write_cell(&self.inner.limits, limits);
    }

    fn paste_sink(&self) -> Arc<dyn PasteSink> {
        read_cell(&self.inner.paste_sink)
    }

    fn audio_muter(&self) -> Arc<dyn AudioMuter> {
        read_cell(&self.inner.audio_muter)
    }

    /* ------------------------------ state ------------------------------ */

    pub fn state_snapshot(&self) -> DictationState {
        read_cell(self.inner.state.as_ref())
    }

    pub fn diagnostics_snapshot(&self) -> ConnectionDiagnostics {
        read_cell(self.inner.diagnostics.as_ref())
    }

    fn update_state(&self, update: impl FnOnce(&mut DictationState)) -> AppResult<DictationState> {
        let mut guard = self
            .inner
            .state
            .write()
            .map_err(|_| AppError::internal("Dictation state lock poisoned"))?;
        update(&mut guard);
        Ok(guard.clone())
    }

    fn update_diagnostics(&self, update: impl FnOnce(&mut ConnectionDiagnostics)) {
        match self.inner.diagnostics.write() {
            Ok(mut guard) => update(&mut guard),
            Err(poisoned) => update(&mut poisoned.into_inner()),
        }
    }

    fn notify(&self, snapshot: &DictationState) {
        if let Some(notifier) = read_cell(&self.inner.notifier).as_ref() {
            notifier.emit_state(snapshot);
        }
    }

    fn show_recorder(&self) {
        if let Some(notifier) = read_cell(&self.inner.notifier).as_ref() {
            notifier.show_recorder();
        }
    }

    /// Flags of the running session, or `None` when the slot is free.
    fn active_flags(&self) -> Option<Arc<SessionFlags>> {
        self.inner.control.lock().ok().and_then(|control| {
            control
                .active
                .as_ref()
                .map(|active| Arc::clone(&active.flags))
        })
    }

    /// `true` while a dictation or retry task owns the session slot.
    pub fn is_busy(&self) -> bool {
        self.active_flags().is_some()
    }

    /// Returns [`ERROR_BUSY`] while a session is running.
    pub fn ensure_not_busy(&self) -> AppResult<()> {
        if self.is_busy() {
            return Err(AppError::new(
                ERROR_BUSY,
                "A dictation session is already running",
            ));
        }
        Ok(())
    }

    fn claim(&self) -> AppResult<Arc<Active>> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| AppError::internal("Dictation coordinator lock poisoned"))?;
        if control.active.is_some() {
            return Err(AppError::new(
                ERROR_BUSY,
                "A dictation session is already running",
            ));
        }
        let stale_warmup = control.warmup.take();
        let session = Arc::new(Active {
            id: Uuid::new_v4().to_string(),
            flags: Arc::new(SessionFlags {
                stop: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
            }),
        });
        control.active = Some(Active {
            id: session.id.clone(),
            flags: Arc::clone(&session.flags),
        });
        drop(control);
        if let Some(warmup) = stale_warmup {
            warmup.cancel();
        }
        Ok(session)
    }

    fn claim_for_start(
        &self,
        settings: &Settings,
    ) -> AppResult<(Arc<Active>, Option<Arc<WarmupHandle>>)> {
        let mut control = self
            .inner
            .control
            .lock()
            .map_err(|_| AppError::internal("Dictation coordinator lock poisoned"))?;
        if control.active.is_some() {
            return Err(AppError::new(
                ERROR_BUSY,
                "A dictation session is already running",
            ));
        }
        let wants_wav = settings.history_retention != HistoryRetention::Never;
        let existing_warmup = control.warmup.take();
        let (session_id, promoted_warmup, stale_warmup) = match existing_warmup {
            Some(warmup) if warmup.matches(&settings.input_device_id, wants_wav) => {
                (warmup.session_id.clone(), Some(warmup), None)
            }
            other => (Uuid::new_v4().to_string(), None, other),
        };
        let session = Arc::new(Active {
            id: session_id,
            flags: Arc::new(SessionFlags {
                stop: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
            }),
        });
        control.active = Some(Active {
            id: session.id.clone(),
            flags: Arc::clone(&session.flags),
        });
        drop(control);
        if let Some(stale) = stale_warmup {
            stale.cancel();
        }
        Ok((session, promoted_warmup))
    }

    fn launch(&self, launch: Launch) {
        let coordinator = self.clone();
        let session_id = match &launch {
            Launch::Start { session, .. } | Launch::Retry { session, .. } => session.id.clone(),
        };
        spawn_detached(async move {
            let guard = ActiveGuard::new(Arc::clone(&coordinator.inner.control), session_id);
            let outcome = match &launch {
                Launch::Start {
                    settings,
                    req,
                    session,
                    warmup,
                } => {
                    coordinator
                        .run_session(settings, req, session, warmup.clone())
                        .await
                }
                Launch::Retry {
                    settings,
                    history_id,
                    session,
                } => coordinator.run_retry(settings, history_id, session).await,
            };
            if let Err(err) = outcome {
                tracing::error!(code = %err.code, message = %err.message, "Dictation session ended with an unexpected error");
                // The recorder must never stay in a live phase without a
                // session behind it.
                let _ = coordinator.publish_terminal(
                    DictationPhase::Failed,
                    Some(notice("internal", FeedbackLevel::Error, 4000)),
                    |state| {
                        state.result = None;
                        state.paste = None;
                    },
                );
            }
            drop(guard);
        });
    }

    /* --------------------------- entry points -------------------------- */

    /// Silently pre-opens local audio capture on hotkey press-down while idle
    /// so the subsequent key-up toggle starts with zero microphone spin-up
    /// delay. Does NOT open any network connection, show the recorder, play
    /// sound cues, or mute other audio (`architecture.md` §6, R16).
    pub fn warmup(&self, settings: &Settings, mode: Mode) {
        if missing_configuration(settings, mode).is_some() || self.inner.mic_test.is_running() {
            return;
        }
        let wants_wav = settings.history_retention != HistoryRetention::Never;
        let (handle, stale_warmup) = {
            let Ok(mut control) = self.inner.control.lock() else {
                return;
            };
            if control.active.is_some() {
                return;
            }
            if control
                .warmup
                .as_ref()
                .is_some_and(|w| w.matches(&settings.input_device_id, wants_wav))
            {
                return;
            }
            let stale = control.warmup.take();
            let id = NEXT_WARMUP_ID.fetch_add(1, Ordering::Relaxed);
            let session_id = Uuid::new_v4().to_string();
            let wav_path =
                recording_path(&self.inner.paths, &session_id, settings.history_retention);
            let handle = Arc::new(WarmupHandle::new(
                id,
                session_id,
                settings.input_device_id.clone(),
                wav_path,
            ));
            control.warmup = Some(Arc::clone(&handle));
            (handle, stale)
        };
        if let Some(stale) = stale_warmup {
            stale.cancel();
        }

        let starter = read_cell(&self.inner.audio);
        let params = CaptureParams {
            device_id: handle.device_id.clone(),
            wav_path: handle.wav_path.clone(),
        };
        let start_handle = Arc::clone(&handle);
        spawn_detached(async move {
            let result = starter.start(params).await;
            start_handle.complete(result);
        });

        // Watchdog: never let an unpromoted warm-up hold the microphone open.
        let control_ref = Arc::clone(&self.inner.control);
        let expiry_id = handle.id;
        spawn_detached(async move {
            tokio::time::sleep(WARMUP_TTL).await;
            let expired = {
                let Ok(mut control) = control_ref.lock() else {
                    return;
                };
                if control.warmup.as_ref().is_some_and(|w| w.id == expiry_id) {
                    control.warmup.take()
                } else {
                    None
                }
            };
            if let Some(w) = expired {
                w.cancel();
            }
        });
    }

    /// Cancels any unpromoted hotkey warm-up capture and cleans up its WAV file.
    pub fn cancel_warmup(&self) {
        let warmup = self
            .inner
            .control
            .lock()
            .ok()
            .and_then(|mut control| control.warmup.take());
        if let Some(w) = warmup {
            w.cancel();
        }
    }

    /// Starts a dictation session and returns immediately; progress is reported
    /// through `dictation:state`.
    pub fn start(&self, settings: &Settings, req: StartDictationReq) -> AppResult<()> {
        // Claim first (atomic against `begin_mic_test`), then end a running
        // microphone test: dictation has priority over the test.
        let (session, warmup) = self.claim_for_start(settings)?;
        self.inner.mic_test.stop();
        self.launch(Launch::Start {
            settings: settings.clone(),
            req,
            session,
            warmup,
        });
        Ok(())
    }

    /// Registers a microphone test. The idle check runs under the same lock as
    /// the session claim, so a dictation start and a microphone test never take
    /// the microphone at the same time. Returns a readable message when a
    /// session or another test is running.
    pub fn begin_mic_test(
        &self,
        emit: MicTestEmitter,
        device_id: Option<String>,
        wav_path: PathBuf,
    ) -> Result<(), String> {
        let stale_warmup = {
            let mut control = self
                .inner
                .control
                .lock()
                .map_err(|_| "Dictation coordinator lock poisoned".to_string())?;
            if control.active.is_some() {
                return Err("A dictation session is running".to_string());
            }
            control.warmup.take()
        };
        if let Some(warmup) = stale_warmup {
            warmup.cancel();
        }
        self.inner.mic_test.start(emit, device_id, wav_path)
    }

    /// Asks the running microphone test to end; `false` when none is running.
    pub fn stop_mic_test(&self) -> bool {
        self.inner.mic_test.stop()
    }

    /// Hotkey / tray behaviour: stops a running recording, otherwise starts one.
    pub fn toggle(&self, settings: &Settings, req: StartDictationReq) -> AppResult<()> {
        match self.state_snapshot().phase {
            DictationPhase::Connecting
            | DictationPhase::Recording
            | DictationPhase::Reconnecting => self.stop(),
            DictationPhase::Processing => Err(AppError::new(
                ERROR_BUSY,
                "The transcript is still being processed",
            )),
            DictationPhase::Idle
            | DictationPhase::Done
            | DictationPhase::Failed
            | DictationPhase::Cancelled => self.start(settings, req),
        }
    }

    /// Requests a clean stop: the tail of the recording is still recognized.
    pub fn stop(&self) -> AppResult<()> {
        if let Some(flags) = self.active_flags() {
            flags.stop.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// Requests a cancel: the recording and its transcript are discarded.
    pub fn cancel(&self) -> AppResult<()> {
        if let Some(flags) = self.active_flags() {
            flags.cancel.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// Re-runs polish/translation (or the recognition when only audio was
    /// saved) for a history record and returns immediately.
    pub fn retry(&self, settings: &Settings, history_id: String) -> AppResult<()> {
        let session = self.claim()?;
        self.launch(Launch::Retry {
            settings: settings.clone(),
            history_id,
            session,
        });
        Ok(())
    }
}

/// Hotkey and tray entry point: toggles a session of `mode` using the current
/// settings. Rejections (for example a running retry) are logged.
///
/// While the guide is on screen, hotkey starts use `DictationSource::Onboarding`
/// so the recorder overlay stays hidden and auto-paste is skipped while
/// `dictation:state` still flows to the main window.
pub fn toggle_from_external<R: Runtime>(app: &AppHandle<R>, mode: Mode) {
    let state = app.state::<AppState>();
    let settings = state.settings_snapshot();
    // The main window is only hidden, never closed, so a guide that is still
    // open inside a hidden window must not change what the hotkey does.
    let guide_on_screen = state.is_onboarding_active()
        && app
            .get_webview_window(crate::windows::WINDOW_MAIN)
            .is_some_and(|window| window.is_visible().unwrap_or(false));
    let source = if guide_on_screen {
        DictationSource::Onboarding
    } else {
        DictationSource::Hotkey
    };
    tracing::debug!(
        ?mode,
        guide_on_screen,
        onboarding_flag = state.is_onboarding_active(),
        "Hotkey toggle received"
    );
    let req = StartDictationReq {
        mode,
        context: None,
        source,
    };
    if let Err(err) = state.dictation.toggle(&settings, req) {
        tracing::warn!(code = %err.code, message = %err.message, "Dictation toggle request rejected");
    }
}

/// Hotkey press-down warm-up entry point: silently pre-opens local audio
/// capture while idle so the upcoming key-up toggle starts immediately.
pub fn warmup_from_external<R: Runtime>(app: &AppHandle<R>, mode: Mode) {
    let state = app.state::<AppState>();
    let settings = state.settings_snapshot();
    state.dictation.warmup(&settings, mode);
}

/// Hotkey warm-up cancellation entry point (called when another key or click
/// cancels a pending lone-modifier press).
pub fn cancel_warmup_from_external<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    state.dictation.cancel_warmup();
}

/// Global `Escape` entry point: cancels an active recording session.
pub fn cancel_from_external<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    if let Err(err) = state.dictation.cancel() {
        tracing::warn!(code = %err.code, message = %err.message, "Dictation cancel request rejected");
    }
}
/* -------------------------------------------------------------------------- */
/* Recording session                                                          */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Live,
    /// Stop requested: waiting for the resampler tail and `Stopped`.
    Draining,
    /// `finish()` sent: waiting for the last final results.
    Finishing,
}

/// How a recording ended.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Termination {
    Stop,
    MaxDuration,
    Cancel,
    MicFailed { code: String, message: String },
    ConnectFailed { message: String },
    PreConnectOverflow,
    AsrFailed { code: String, message: String },
    ReconnectFailed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitKind {
    Initial,
    Reconnect,
}

type SharedSession = Arc<AsyncMutex<Box<dyn AsrSession>>>;

enum Link {
    /// No usable session; a connect attempt may be in flight.
    Waiting,
    Online(SharedSession),
    /// `finish()` was called and trailing results are still expected.
    Finishing {
        session: SharedSession,
        flushed: Option<Result<(), AsrError>>,
        last_event_at: Instant,
        finals: usize,
    },
    Closed,
}

enum AsrSignal {
    Connected {
        generation: u64,
        result: Result<SharedSession, AsrError>,
    },
    Finished(Result<(), AsrError>),
    Event {
        generation: u64,
        event: AsrEvent,
    },
}

/// What the session loop attends to next.
enum Step {
    Capture(Option<CaptureEvent>),
    Signal(Option<AsrSignal>),
    Tick,
}

/// Result of the recording stage of one session.
struct CaptureOutcome {
    termination: Termination,
    transcript: String,
    recorded_ms: u64,
    /// Absolute path of the recording, only when the file exists.
    wav_path: Option<PathBuf>,
    wav_error: Option<String>,
}

impl CaptureOutcome {
    fn without_capture(termination: Termination) -> Self {
        Self {
            termination,
            transcript: String::new(),
            recorded_ms: 0,
            wav_path: None,
            wav_error: None,
        }
    }
}

async fn pump_asr_events(
    mut events: mpsc::UnboundedReceiver<AsrEvent>,
    signals: mpsc::UnboundedSender<AsrSignal>,
    generation: u64,
) {
    while let Some(event) = events.recv().await {
        if signals
            .send(AsrSignal::Event { generation, event })
            .is_err()
        {
            break;
        }
    }
}

async fn recv_from(source: &mut Option<Box<dyn AudioSource>>) -> Option<CaptureEvent> {
    match source {
        Some(source) => source.recv().await,
        None => None,
    }
}

fn idle_hints() -> DictationHints {
    DictationHints {
        quiet_voice: false,
        network_unstable: false,
        upload_slow: false,
        finish_tip: false,
        shortcut_tip: false,
        duration_warning: false,
        reconnecting: false,
    }
}

/// One live dictation session: capture events in, state snapshots out.
struct LiveSession<'a> {
    coordinator: &'a DictationCoordinator,
    session: &'a Active,
    limits: SessionLimits,
    asr_config: AsrConfig,
    sounds: bool,
    live_transcript: bool,
    started: Instant,
    capture: Option<Box<dyn AudioSource>>,
    capture_stopped: Option<StoppedInfo>,
    asr_tx: mpsc::UnboundedSender<AsrSignal>,
    asr_rx: mpsc::UnboundedReceiver<AsrSignal>,
    accumulator: AsrTranscriptAccumulator,
    /// Frames captured since the last final result (reconnect replay window).
    replay: VecDeque<PcmFrame>,
    /// Number of `replay` frames the current ASR session already accepted.
    sent: usize,
    /// Number of `replay` frames covered by a final result. Frames after this
    /// point were never confirmed, so a reconnect sends them again.
    acked: usize,
    link: Link,
    wait_kind: WaitKind,
    attempts_used: u32,
    retry_at: Option<Instant>,
    connect_deadline: Option<Instant>,
    /// Increased for every connect attempt; results of older attempts are ignored.
    generation: u64,
    ever_connected: bool,
    reconnecting: bool,
    stage: Stage,
    stage_deadline: Option<Instant>,
    termination: Option<Termination>,
    recorded_ms: u64,
    level: f32,
    voice_active: bool,
    hints: DictationHints,
    window_started: Instant,
    window_peak: f32,
    previous_window_peak: f32,
    pending_bytes: usize,
    dirty: bool,
    last_emit: Option<Instant>,
    phase: DictationPhase,
}

impl<'a> LiveSession<'a> {
    fn new(
        coordinator: &'a DictationCoordinator,
        session: &'a Active,
        settings: &Settings,
        capture: Box<dyn AudioSource>,
    ) -> Self {
        let (asr_tx, asr_rx) = mpsc::unbounded_channel();
        let started = Instant::now();
        Self {
            limits: read_cell(&coordinator.inner.limits),
            asr_config: settings.asr.clone(),
            sounds: settings.interaction_sounds,
            live_transcript: settings.show_live_transcript,
            started,
            capture: Some(capture),
            capture_stopped: None,
            asr_tx,
            asr_rx,
            accumulator: AsrTranscriptAccumulator::default(),
            replay: VecDeque::new(),
            sent: 0,
            acked: 0,
            link: Link::Waiting,
            wait_kind: WaitKind::Initial,
            attempts_used: 0,
            retry_at: None,
            connect_deadline: None,
            generation: 0,
            ever_connected: false,
            reconnecting: false,
            stage: Stage::Live,
            stage_deadline: None,
            termination: None,
            recorded_ms: 0,
            level: 0.0,
            voice_active: false,
            hints: idle_hints(),
            window_started: started,
            window_peak: 0.0,
            previous_window_peak: 0.0,
            pending_bytes: 0,
            dirty: true,
            last_emit: None,
            phase: DictationPhase::Connecting,
            coordinator,
            session,
        }
    }

    fn elapsed_ms(&self, now: Instant) -> u64 {
        now.duration_since(self.started).as_millis() as u64
    }

    fn transcript(&self) -> String {
        if self.live_transcript {
            self.accumulator.preview()
        } else {
            String::new()
        }
    }

    async fn run(&mut self) -> Termination {
        self.launch_connect();
        let interval = self.limits.emit_interval;
        let mut next_tick = Instant::now() + interval;
        loop {
            if let Some(termination) = self.tick() {
                return termination;
            }
            let capture_open = self.stage != Stage::Finishing && self.capture.is_some();
            let step = tokio::select! {
                event = recv_from(&mut self.capture), if capture_open => Step::Capture(event),
                signal = self.asr_rx.recv() => Step::Signal(signal),
                _ = tokio::time::sleep_until(next_tick) => Step::Tick,
            };
            // Fixed 50 ms cadence: the tick keeps its own schedule, so
            // snapshots leave at most 20 times per second even while the 40 ms
            // audio frames keep the loop busy.
            if matches!(step, Step::Tick) {
                next_tick += interval;
                if next_tick <= Instant::now() {
                    next_tick = Instant::now() + interval;
                }
            }
            let finished = match step {
                Step::Capture(event) => self.on_capture_channel(event).await,
                Step::Signal(signal) => self.on_signal_channel(signal).await,
                Step::Tick => None,
            };
            if let Some(termination) = finished {
                return termination;
            }
        }
    }

    /// Starts a connect attempt (with a fresh event pump) in the background.
    /// Results of earlier attempts are ignored through `generation`.
    fn launch_connect(&mut self) {
        self.generation += 1;
        self.retry_at = None;
        self.connect_deadline = Some(Instant::now() + self.limits.connect_timeout);
        self.link = Link::Waiting;
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let provider = read_cell(&self.coordinator.inner.provider);
        let config = self.asr_config.clone();
        let signals = self.asr_tx.clone();
        let generation = self.generation;
        spawn_detached(pump_asr_events(event_rx, signals, generation));
        let signals = self.asr_tx.clone();
        spawn_detached(async move {
            let result = provider
                .connect(&config, event_tx)
                .await
                .map(|session| Arc::new(AsyncMutex::new(session)));
            let _ = signals.send(AsrSignal::Connected { generation, result });
        });
    }

    fn tick(&mut self) -> Option<Termination> {
        let now = Instant::now();
        if self.stage == Stage::Live {
            let flags = &self.session.flags;
            if flags.cancel.load(Ordering::Acquire) {
                return Some(Termination::Cancel);
            }
            if self.elapsed_ms(now) >= self.limits.max_duration_ms {
                self.begin_drain(Termination::MaxDuration, now);
            } else if flags.stop.load(Ordering::Acquire) {
                self.begin_drain(Termination::Stop, now);
            } else {
                self.update_hints(now);
            }
        } else if now >= self.stage_deadline.unwrap_or(now) {
            if self.stage == Stage::Draining {
                // The capture source did not report its tail in time.
                self.begin_finish();
            } else {
                return self.pending_termination();
            }
        }
        if self.retry_at.is_some_and(|retry_at| now >= retry_at) {
            self.launch_connect();
        }
        if let Some(deadline) = self.connect_deadline {
            if now >= deadline {
                let error = AsrError::Connect {
                    code: "timeout".to_string(),
                    message: "Speech service connection timed out".to_string(),
                };
                if let Some(termination) = self.on_connect_failed(error, now) {
                    return Some(termination);
                }
            }
        }
        if self.is_final_wait_settled(now) {
            return self.pending_termination();
        }
        self.emit_if_due(now);
        None
    }

    async fn on_capture_channel(&mut self, event: Option<CaptureEvent>) -> Option<Termination> {
        let Some(event) = event else {
            self.capture = None;
            if self.stage == Stage::Draining {
                return self.begin_finish();
            }
            tracing::warn!(
                session_id = %self.session.id,
                "Audio capture closed unexpectedly"
            );
            return Some(Termination::MicFailed {
                code: "unavailable".to_string(),
                message: "Audio capture stopped unexpectedly".to_string(),
            });
        };
        self.on_capture(event).await
    }

    async fn on_capture(&mut self, event: CaptureEvent) -> Option<Termination> {
        match event {
            CaptureEvent::Frame(frame) => {
                self.observe_level(frame.level);
                self.push_replay(frame);
                let unsent = self.replay.len().saturating_sub(self.sent);
                if !self.ever_connected && unsent > self.limits.pre_connect_frames {
                    tracing::warn!(
                        session_id = %self.session.id,
                        unsent_frames = unsent,
                        "Pre-connect audio buffer overflow"
                    );
                    return Some(Termination::PreConnectOverflow);
                }
                self.flush_pending().await;
                None
            }
            CaptureEvent::StreamRebuilt {
                sample_rate,
                channels,
            } => {
                tracing::info!(
                    session_id = %self.session.id,
                    sample_rate,
                    channels,
                    "Audio input stream rebuilt"
                );
                None
            }
            CaptureEvent::Failed { code, message } => {
                self.capture = None;
                Some(Termination::MicFailed { code, message })
            }
            CaptureEvent::Stopped {
                wav_path,
                wav_error,
            } => {
                self.capture = None;
                self.capture_stopped = Some(StoppedInfo {
                    wav_path,
                    wav_error,
                });
                if self.stage == Stage::Draining {
                    self.begin_finish()
                } else {
                    None
                }
            }
        }
    }

    fn observe_level(&mut self, level: f32) {
        self.level = (level * LEVEL_GAIN).clamp(0.0, 1.0);
        self.voice_active = level >= VOICE_LEVEL;
        self.window_peak = self.window_peak.max(level);
        self.dirty = true;
    }

    fn update_hints(&mut self, now: Instant) {
        let before = self.hints.clone();
        if now.duration_since(self.window_started) >= QUIET_WINDOW {
            self.previous_window_peak = self.window_peak;
            self.window_peak = 0.0;
            self.window_started = now;
        }
        let elapsed = self.elapsed_ms(now);
        self.hints.duration_warning = elapsed >= self.limits.duration_warning_ms;
        self.hints.quiet_voice = elapsed >= QUIET_AFTER.as_millis() as u64
            && self.accumulator.is_empty()
            && self.window_peak.max(self.previous_window_peak) < QUIET_LEVEL;
        if self.hints != before {
            self.dirty = true;
        }
    }

    fn push_replay(&mut self, frame: PcmFrame) {
        // When the window is full the oldest frames go first; those are the
        // ones the current session already accepted.
        while self.replay.len() >= self.limits.replay_frames {
            if self.replay.pop_front().is_some() {
                self.sent = self.sent.saturating_sub(1);
                self.acked = self.acked.saturating_sub(1);
            }
        }
        self.replay.push_back(frame);
    }

    /// Sends every replay frame the current session has not accepted yet.
    async fn flush_pending(&mut self) {
        let session = match &self.link {
            Link::Online(session) => Arc::clone(session),
            // Frames keep piling up in the pre-connect buffer or while a
            // reconnect is pending: keep the diagnostics counter current.
            _ => {
                self.sync_pending_bytes();
                return;
            }
        };
        let mut asr = session.lock().await;
        while self.sent < self.replay.len() {
            let sent = tokio::time::timeout(
                self.limits.send_timeout,
                asr.send_audio(&self.replay[self.sent].samples),
            )
            .await;
            match sent {
                Ok(Ok(())) => self.sent += 1,
                Ok(Err(error)) => {
                    drop(asr);
                    self.link_broke(&error);
                    break;
                }
                Err(_) => {
                    drop(asr);
                    self.link_broke(&AsrError::Send(
                        "Audio upload stalled before the speech service acknowledged it"
                            .to_string(),
                    ));
                    break;
                }
            }
        }
        self.sync_pending_bytes();
    }

    fn sync_pending_bytes(&mut self) {
        let pending = self.replay.len().saturating_sub(self.sent) * FRAME_BYTES;
        if pending != self.pending_bytes {
            self.pending_bytes = pending;
            self.coordinator
                .update_diagnostics(|diagnostics| diagnostics.pending_audio_bytes = pending);
        }
    }

    /// Handles a lost or failing link while audio is still arriving.
    fn link_broke(&mut self, cause: &AsrError) {
        if matches!(self.link, Link::Waiting) {
            return;
        }
        tracing::warn!(
            session_id = %self.session.id,
            code = %cause.code(),
            message = %cause.message(),
            "Speech service link lost"
        );
        self.link = Link::Waiting;
        self.wait_kind = WaitKind::Reconnect;
        self.attempts_used = 0;
        self.reconnecting = true;
        // Audio the lost session took without returning a final result is
        // sent again on the next connection.
        self.sent = self.acked;
        self.coordinator
            .update_diagnostics(|diagnostics| diagnostics.reconnect_count += 1);
        if self.stage == Stage::Live {
            self.hints.reconnecting = true;
            self.set_phase(DictationPhase::Reconnecting);
        }
        self.launch_connect();
    }

    /// Records a failed connect attempt; schedules a retry or ends the session.
    fn on_connect_failed(&mut self, error: AsrError, now: Instant) -> Option<Termination> {
        tracing::warn!(
            session_id = %self.session.id,
            code = %error.code(),
            message = %error.message(),
            "Speech service connection attempt failed"
        );
        self.connect_deadline = None;
        // Results of the attempt that just failed or timed out are ignored.
        self.generation += 1;
        self.link = Link::Waiting;
        self.attempts_used += 1;
        let detail = format!("{}: {}", error.code(), error.message());
        self.coordinator
            .update_diagnostics(|diagnostics| diagnostics.last_error = Some(detail));
        if self.attempts_used > self.limits.reconnect_attempts {
            let message = format!("Speech service connection failed: {}", error.message());
            return Some(match self.wait_kind {
                WaitKind::Initial => Termination::ConnectFailed { message },
                WaitKind::Reconnect => Termination::ReconnectFailed { message },
            });
        }
        let index = self.attempts_used as usize - 1;
        let backoff = self
            .limits
            .reconnect_backoff
            .get(index)
            .or_else(|| self.limits.reconnect_backoff.last())
            .copied()
            .unwrap_or(Duration::from_millis(300));
        self.retry_at = Some(now + backoff);
        None
    }

    async fn on_connected(
        &mut self,
        generation: u64,
        session: SharedSession,
    ) -> Option<Termination> {
        if generation != self.generation || !matches!(self.link, Link::Waiting) {
            return None;
        }
        self.connect_deadline = None;
        self.ever_connected = true;
        self.attempts_used = 0;
        self.link = Link::Online(session);
        self.coordinator.update_diagnostics(|diagnostics| {
            diagnostics.last_connect_ms = Some(Utc::now().timestamp_millis());
        });
        // Frames captured before the handshake go out first, in order.
        self.flush_pending().await;
        if matches!(self.link, Link::Online(_)) {
            match self.stage {
                Stage::Live => {
                    let recovered = self.reconnecting;
                    self.reconnecting = false;
                    self.hints.reconnecting = false;
                    if recovered {
                        self.hints.network_unstable = true;
                    }
                    self.set_phase(DictationPhase::Recording);
                }
                Stage::Draining | Stage::Finishing => return self.begin_finish(),
            }
        }
        None
    }

    async fn on_signal_channel(&mut self, signal: Option<AsrSignal>) -> Option<Termination> {
        match signal {
            Some(AsrSignal::Connected { generation, result }) => match result {
                Ok(session) => self.on_connected(generation, session).await,
                Err(error) => {
                    if generation == self.generation && matches!(self.link, Link::Waiting) {
                        self.on_connect_failed(error, Instant::now())
                    } else {
                        None
                    }
                }
            },
            Some(AsrSignal::Finished(result)) => {
                if let Link::Finishing { flushed, .. } = &mut self.link {
                    // The quiet period stays measured from the last result of
                    // the service: a sentence that is still owed can produce
                    // two finals in a row, and both must be collected.
                    *flushed = Some(result);
                    self.dirty = true;
                }
                None
            }
            Some(AsrSignal::Event { generation, event }) => self.on_asr_event(generation, event),
            None => self.pending_termination(),
        }
    }

    fn on_asr_event(&mut self, generation: u64, event: AsrEvent) -> Option<Termination> {
        if generation != self.generation {
            return None;
        }
        let online = matches!(self.link, Link::Online(_));
        let finishing = matches!(self.link, Link::Finishing { .. });
        match event {
            AsrEvent::Interim { text } => {
                if self.accumulator.push_interim(&text) {
                    self.mark_result();
                }
                None
            }
            AsrEvent::Final { text, .. } => {
                self.accumulator.push_final(&text);
                // Everything up to this point is safe: a reconnect only has
                // to replay what was said afterwards.
                self.acked = self.replay.len();
                if let Link::Finishing {
                    finals,
                    last_event_at,
                    ..
                } = &mut self.link
                {
                    *finals += 1;
                    *last_event_at = Instant::now();
                }
                self.mark_result();
                None
            }
            AsrEvent::Error { code, message } => {
                let detail = format!("{code}: {message}");
                self.coordinator
                    .update_diagnostics(|diagnostics| diagnostics.last_error = Some(detail));
                if online {
                    Some(Termination::AsrFailed { code, message })
                } else if finishing {
                    self.link = Link::Closed;
                    self.pending_termination()
                } else {
                    None
                }
            }
            AsrEvent::Closed { reason } => {
                if online {
                    self.link_broke(&AsrError::Closed(reason));
                    None
                } else if finishing {
                    self.link = Link::Closed;
                    self.pending_termination()
                } else {
                    None
                }
            }
        }
    }

    fn mark_result(&mut self) {
        self.dirty = true;
        if self
            .coordinator
            .diagnostics_snapshot()
            .first_interim_ms
            .is_none()
        {
            self.coordinator.update_diagnostics(|diagnostics| {
                diagnostics.first_interim_ms = Some(Utc::now().timestamp_millis());
            });
        }
    }

    /// Moves from recording to the drain phase after a stop or the time limit.
    fn begin_drain(&mut self, termination: Termination, now: Instant) {
        self.recorded_ms = self.elapsed_ms(now);
        self.termination = Some(termination);
        self.stage = Stage::Draining;
        self.stage_deadline = Some(now + self.limits.drain_limit);
        self.level = 0.0;
        self.voice_active = false;
        self.hints.quiet_voice = false;
        self.hints.reconnecting = false;
        if let Some(capture) = &self.capture {
            capture.stop();
        }
        play_cue(SoundCue::Stop, self.sounds);
        self.set_phase(DictationPhase::Processing);
    }

    fn is_final_wait_settled(&self, now: Instant) -> bool {
        match &self.link {
            Link::Finishing {
                flushed,
                last_event_at,
                finals,
                ..
            } => {
                let quiet = now.duration_since(*last_event_at) >= self.limits.final_quiet;
                match flushed {
                    // The trailing silence went out: done once a final result
                    // arrived and the service stopped sending.
                    Some(Ok(())) => *finals > 0 && quiet,
                    // The tail could not be sent: only collect what is already
                    // on its way (quiet period), bounded by the stage deadline.
                    Some(Err(_)) => quiet,
                    None => false,
                }
            }
            _ => false,
        }
    }

    /// Starts the final wait: `AsrSession::finish` sends the trailing silence.
    /// The whole step (silence, last results) is bounded by `final_wait`.
    fn begin_finish(&mut self) -> Option<Termination> {
        let now = Instant::now();
        let session = match &self.link {
            Link::Online(session) => Arc::clone(session),
            Link::Waiting => {
                // A (re)connect is still in flight: give it the final wait
                // window so the tail of the recording is not lost.
                self.stage = Stage::Finishing;
                self.stage_deadline = Some(now + self.limits.final_wait);
                return None;
            }
            Link::Finishing { .. } => return None,
            Link::Closed => return self.pending_termination(),
        };
        // A transcript that already ends with a final and has no pending
        // interim is complete; otherwise the last segment is still owed.
        let settled = self.accumulator.final_count() > 0
            && self.accumulator.preview() == self.accumulator.joined_finals();
        self.stage = Stage::Finishing;
        self.stage_deadline = Some(now + self.limits.final_wait);
        self.link = Link::Finishing {
            session: Arc::clone(&session),
            flushed: None,
            last_event_at: now,
            finals: usize::from(settled),
        };
        let signals = self.asr_tx.clone();
        let finish_timeout = self.limits.final_wait;
        spawn_detached(async move {
            let finished = async { session.lock().await.finish().await };
            let result = tokio::time::timeout(finish_timeout, finished)
                .await
                .unwrap_or_else(|_| {
                    Err(AsrError::Send(
                        "Trailing silence could not be sent before the timeout".to_string(),
                    ))
                });
            let _ = signals.send(AsrSignal::Finished(result));
        });
        None
    }

    fn pending_termination(&mut self) -> Option<Termination> {
        self.termination.clone().or(Some(Termination::Stop))
    }

    /// Ends the recording stage for every termination: shows the processing
    /// phase, stops the capture, waits briefly for the WAV writer to close and
    /// aborts the ASR session.
    async fn settle(&mut self) {
        if self.stage == Stage::Live {
            self.level = 0.0;
            self.voice_active = false;
            self.hints.quiet_voice = false;
            self.hints.reconnecting = false;
            self.set_phase(DictationPhase::Processing);
        }
        self.stage = Stage::Finishing;
        let deadline = Instant::now() + self.limits.drain_limit.min(CANCEL_DRAIN_LIMIT);
        if let Some(mut capture) = self.capture.take() {
            capture.stop();
            while let Ok(Some(event)) = tokio::time::timeout_at(deadline, capture.recv()).await {
                if let CaptureEvent::Stopped {
                    wav_path,
                    wav_error,
                } = event
                {
                    self.capture_stopped = Some(StoppedInfo {
                        wav_path,
                        wav_error,
                    });
                    break;
                }
            }
        }
        let session = match &self.link {
            Link::Online(session) | Link::Finishing { session, .. } => Some(Arc::clone(session)),
            Link::Waiting | Link::Closed => None,
        };
        if let Some(session) = session {
            let abort = async {
                session.lock().await.abort().await;
            };
            let _ = tokio::time::timeout(ABORT_TIMEOUT, abort).await;
        }
        self.sync_pending_bytes();
    }

    fn into_outcome(mut self, termination: Termination) -> CaptureOutcome {
        self.sync_pending_bytes();
        let recorded_ms = if self.recorded_ms > 0 {
            self.recorded_ms
        } else {
            self.elapsed_ms(Instant::now())
        };
        CaptureOutcome {
            termination,
            transcript: self.accumulator.final_transcript(),
            recorded_ms,
            wav_path: self
                .capture_stopped
                .as_ref()
                .and_then(|stopped| stopped.wav_path.clone())
                .filter(|path| path.is_file()),
            wav_error: self.capture_stopped.and_then(|stopped| stopped.wav_error),
        }
    }

    fn set_phase(&mut self, phase: DictationPhase) {
        if self.phase != phase {
            self.phase = phase;
            self.publish();
        }
    }

    fn publish(&self) {
        let phase = self.phase;
        let level = self.level;
        let voice_active = self.voice_active;
        let transcript = self.transcript();
        let hints = self.hints.clone();
        match self.coordinator.update_state(|state| {
            state.phase = phase;
            state.level = level;
            state.voice_active = voice_active;
            state.transcript = transcript;
            state.hints = hints;
        }) {
            Ok(snapshot) => self.coordinator.notify(&snapshot),
            Err(err) => tracing::warn!(
                code = %err.code,
                message = %err.message,
                "Dictation state could not be published"
            ),
        }
    }

    fn emit_if_due(&mut self, now: Instant) {
        if !self.dirty {
            return;
        }
        if self
            .last_emit
            .is_some_and(|last_emit| now.duration_since(last_emit) < self.limits.emit_interval)
        {
            return;
        }
        self.last_emit = Some(now);
        self.dirty = false;
        self.publish();
    }
}

impl DictationCoordinator {
    /// Publishes a terminal state: level and hints reset, `feedback` shown.
    fn publish_terminal(
        &self,
        phase: DictationPhase,
        feedback: Option<FeedbackNotice>,
        update: impl FnOnce(&mut DictationState),
    ) -> AppResult<DictationState> {
        let snapshot = self.update_state(|state| {
            state.phase = phase;
            state.level = 0.0;
            state.voice_active = false;
            state.hints = idle_hints();
            state.feedback = feedback;
            update(state);
        })?;
        self.notify(&snapshot);
        Ok(snapshot)
    }

    /// Ends a session that could not start; the recorder is shown (except
    /// during onboarding) so the user sees the reason.
    fn fail_start(
        &self,
        session_id: &str,
        mode: Mode,
        source: DictationSource,
        feedback: FeedbackNotice,
    ) -> AppResult<()> {
        // The reset must happen before the terminal fields are written:
        // `publish_terminal` runs its closure last.
        self.update_state(|state| {
            *state = DictationState::idle();
            state.session_id = Some(session_id.to_string());
            state.mode = mode;
        })?;
        self.publish_terminal(DictationPhase::Failed, Some(feedback), |_| {})?;
        if source != DictationSource::Onboarding {
            self.show_recorder();
        }
        Ok(())
    }

    /// Recording stage of one session: audio in, transcript out.
    async fn record(
        &self,
        settings: &Settings,
        session: &Active,
        warmup: Option<Arc<WarmupHandle>>,
    ) -> CaptureOutcome {
        let params = CaptureParams {
            device_id: settings.input_device_id.clone(),
            wav_path: recording_path(&self.inner.paths, &session.id, settings.history_retention),
        };
        let capture_result = match warmup {
            Some(handle) => match handle.take().await {
                Some(result) => result,
                None => read_cell(&self.inner.audio).start(params).await,
            },
            None => read_cell(&self.inner.audio).start(params).await,
        };
        let capture = match capture_result {
            Ok(capture) => capture,
            Err(error) => {
                tracing::warn!(
                    code = %error.code(),
                    message = %error.to_string(),
                    "Audio capture could not be started"
                );
                return CaptureOutcome::without_capture(Termination::MicFailed {
                    code: error.code().to_string(),
                    message: error.to_string(),
                });
            }
        };
        let mut live = LiveSession::new(self, session, settings, capture);
        let termination = live.run().await;
        // Stop the capture and close the ASR link for every ending, so the
        // recording file is complete before it is stored or removed and no
        // audio thread or socket outlives the session.
        live.settle().await;
        if termination == Termination::Cancel {
            play_cue(SoundCue::Cancel, settings.interaction_sounds);
        }
        live.into_outcome(termination)
    }

    async fn run_session(
        &self,
        settings: &Settings,
        req: &StartDictationReq,
        session: &Active,
        warmup: Option<Arc<WarmupHandle>>,
    ) -> AppResult<()> {
        if let Some(feedback) = missing_configuration(settings, req.mode) {
            if let Some(handle) = warmup {
                handle.cancel();
            }
            self.fail_start(&session.id, req.mode, req.source, feedback)?;
            return Ok(());
        }
        let target = if req.source == DictationSource::Onboarding {
            TargetSnapshot::default()
        } else {
            self.paste_sink().capture_target()
        };
        // Muted audio is restored when `mute` goes out of scope, even on panic.
        let mute = MuteGuard::new(self.audio_muter(), settings.mute_other_audio);
        play_cue(SoundCue::Start, settings.interaction_sounds);
        self.update_diagnostics(|diagnostics| *diagnostics = ConnectionDiagnostics::default());
        self.update_state(|state| {
            *state = DictationState::idle();
            state.session_id = Some(session.id.clone());
            state.mode = req.mode;
            state.phase = DictationPhase::Connecting;
            state.started_at = Some(Utc::now().timestamp_millis());
        })?;
        let snapshot = self.state_snapshot();
        self.notify(&snapshot);
        if req.source != DictationSource::Onboarding {
            self.show_recorder();
        }

        let outcome = self.record(settings, session, warmup).await;
        let mute_error = mute.disarm();
        self.finish_session(settings, req, &session.id, &target, outcome, mute_error)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn finish_session(
        &self,
        settings: &Settings,
        req: &StartDictationReq,
        session_id: &str,
        target: &TargetSnapshot,
        outcome: CaptureOutcome,
        mute_error: Option<String>,
    ) -> AppResult<()> {
        let termination = outcome.termination.clone();
        match &termination {
            Termination::Cancel => {
                remove_recording(outcome.wav_path.as_deref());
                let feedback = mute_error
                    .map(|_| notice("muteRestoreFailed", FeedbackLevel::Error, 0))
                    .unwrap_or_else(|| notice("cancelled", FeedbackLevel::Info, 1200));
                self.publish_terminal(DictationPhase::Cancelled, Some(feedback), |state| {
                    state.transcript.clear();
                    state.result = None;
                    state.paste = None;
                })?;
            }
            Termination::MicFailed { message, .. } if outcome.transcript.is_empty() => {
                remove_recording(outcome.wav_path.as_deref());
                let message = message.clone();
                self.update_diagnostics(|diagnostics| {
                    diagnostics.last_error = Some(format!("microphone unavailable: {message}"));
                });
                let feedback = mute_error
                    .map(|_| notice("muteRestoreFailed", FeedbackLevel::Error, 0))
                    .unwrap_or_else(|| notice("micUnavailable", FeedbackLevel::Error, 0));
                self.publish_terminal(DictationPhase::Failed, Some(feedback), |state| {
                    state.transcript.clear();
                    state.result = None;
                    state.paste = None;
                })?;
            }
            // The speech service could not be reached before the buffered
            // audio exceeded its limit: nothing of the recording was sent.
            Termination::ConnectFailed { .. } | Termination::PreConnectOverflow => {
                let message = match &termination {
                    Termination::ConnectFailed { message } => message.clone(),
                    _ => "Speech service connection failed: buffered audio exceeded its limit"
                        .to_string(),
                };
                remove_recording(outcome.wav_path.as_deref());
                self.update_diagnostics(|diagnostics| diagnostics.last_error = Some(message));
                let feedback = mute_error
                    .map(|_| notice("muteRestoreFailed", FeedbackLevel::Error, 0))
                    .unwrap_or_else(|| notice("networkError", FeedbackLevel::Error, 4000));
                self.publish_terminal(DictationPhase::Failed, Some(feedback), |state| {
                    state.transcript.clear();
                    state.result = None;
                    state.paste = None;
                })?;
            }
            _ => {
                return self
                    .complete(settings, req, session_id, target, &outcome, mute_error)
                    .await;
            }
        }
        self.update_diagnostics(|diagnostics| diagnostics.pending_audio_bytes = 0);
        Ok(())
    }
}
/* -------------------------------------------------------------------------- */
/* Completion                                                                 */
/* -------------------------------------------------------------------------- */

const FILE_FRAME_MS: u64 = 40;
const FILE_SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// Text produced by the post-processing step of one session or retry.
struct Processed {
    mode: Mode,
    text: String,
    /// Recognized text when the retry re-ran the speech recognition.
    source_text: Option<String>,
    polish_applied: bool,
    status: HistoryStatus,
    failure_code: Option<String>,
    failure_retryable: bool,
}

/// Why re-recognizing a saved recording failed.
#[derive(Debug)]
pub enum RecognitionError {
    NotConfigured,
    NoAudio,
    Audio(String),
    Asr(AsrError),
    Service { code: String, message: String },
    Empty,
}

impl fmt::Display for RecognitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured => write!(f, "speech service is not configured"),
            Self::NoAudio => write!(f, "the record has no saved recording"),
            Self::Audio(message) => write!(f, "recording could not be read: {message}"),
            Self::Asr(error) => write!(
                f,
                "speech service error {}: {}",
                error.code(),
                error.message()
            ),
            Self::Service { code, message } => write!(f, "speech service error {code}: {message}"),
            Self::Empty => write!(f, "no speech was recognized in the recording"),
        }
    }
}

/// What a retry has to do for a history record.
enum RetryPlan {
    /// The source text exists: re-run polish/translation.
    Text,
    /// Only the recording exists: recognize it again first.
    Audio(PathBuf),
}

fn result_kind(mode: Mode) -> DictationResultKind {
    match mode {
        Mode::Translate => DictationResultKind::Translation,
        Mode::Dictate => DictationResultKind::Dictation,
    }
}

/// Notice shown when automatic insertion was requested but did not happen.
/// Until Rust Lane R2 installs a real paste sink the result is reported as
/// `notSupportedYet`, which is expected and therefore not a fallback.
fn paste_fallback(settings: &Settings, paste: Option<&PasteResult>) -> Option<FeedbackNotice> {
    let paste = paste?;
    let fell_back = settings.auto_paste
        && paste.status != PasteStatus::Pasted
        && paste.code != PASTE_CODE_NOT_SUPPORTED_YET;
    fell_back.then(|| notice("pasteFallback", FeedbackLevel::Warning, 5000))
}

/// Decides how a history record can be retried, or why it cannot.
fn retry_plan(
    item: &HistoryItem,
    audio_path: Option<&str>,
    paths: &AppPaths,
    settings: &Settings,
) -> Result<RetryPlan, FeedbackNotice> {
    let needs_text_service = match item.mode {
        Mode::Translate => true,
        Mode::Dictate => settings.polish_enabled,
    };
    if needs_text_service && !llm_configured(&settings.llm) {
        return Err(notice(
            "llmNotConfigured",
            FeedbackLevel::ActionRequired,
            6000,
        ));
    }
    if !item.source_text.trim().is_empty() {
        return Ok(RetryPlan::Text);
    }
    let recording = audio_path
        .and_then(|relative| paths.resolve_audio_path(relative))
        .filter(|path| path.is_file());
    match recording {
        Some(path) if asr_configured(&settings.asr) => Ok(RetryPlan::Audio(path)),
        Some(_) => Err(notice("notConfigured", FeedbackLevel::ActionRequired, 6000)),
        None => Err(notice("audioEmpty", FeedbackLevel::Info, 2500)),
    }
}

/// Reads a 16 kHz mono 16-bit PCM WAV file into 40 ms frames; a partial last
/// frame is padded with silence.
pub fn read_wav_frames(path: &Path) -> Result<Vec<Vec<i16>>, String> {
    let size = std::fs::metadata(path)
        .map_err(|err| format!("Recording could not be read: {err}"))?
        .len();
    if size > FILE_MAX_BYTES {
        return Err(format!(
            "Recording is too large to recognize again ({size} bytes)"
        ));
    }
    let mut reader = hound::WavReader::open(path)
        .map_err(|err| format!("Recording could not be opened: {err}"))?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int
        || spec.bits_per_sample != 16
        || spec.channels != 1
        || spec.sample_rate != TARGET_SAMPLE_RATE
    {
        return Err(format!(
            "Recording format is not supported ({} Hz, {} channel(s), {} bit); expected 16 kHz mono 16-bit",
            spec.sample_rate, spec.channels, spec.bits_per_sample
        ));
    }
    let mut frames = Vec::new();
    let mut current = Vec::with_capacity(FRAME_SAMPLES);
    for sample in reader.samples::<i16>() {
        current.push(sample.map_err(|err| format!("Recording could not be decoded: {err}"))?);
        if current.len() == FRAME_SAMPLES {
            frames.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        current.resize(FRAME_SAMPLES, 0);
        frames.push(current);
    }
    Ok(frames)
}

/// Streams a saved recording through the ASR provider and returns the
/// recognized text (final results concatenated in order).
pub async fn transcribe_wav_file(
    provider: &dyn AsrProvider,
    config: &AsrConfig,
    path: &Path,
) -> Result<String, RecognitionError> {
    if !asr_configured(config) {
        return Err(RecognitionError::NotConfigured);
    }
    let source = path.to_path_buf();
    let frames = run_blocking(move || read_wav_frames(&source))
        .await
        .map_err(RecognitionError::Audio)?
        .map_err(RecognitionError::Audio)?;
    let total_ms = frames.len() as u64 * FILE_FRAME_MS;

    let (event_tx, mut event_rx): (AsrEventSender, _) = mpsc::unbounded_channel();
    let mut asr = provider
        .connect(config, event_tx)
        .await
        .map_err(RecognitionError::Asr)?;
    for frame in &frames {
        match tokio::time::timeout(FILE_SEND_TIMEOUT, asr.send_audio(frame)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                asr.abort().await;
                return Err(RecognitionError::Asr(error));
            }
            Err(_) => {
                asr.abort().await;
                return Err(RecognitionError::Asr(AsrError::Send(
                    "Audio upload stalled before the speech service acknowledged it".to_string(),
                )));
            }
        }
    }
    // `finish()` sends the trailing silence; final results keep arriving.
    if let Err(error) = asr.finish().await {
        asr.abort().await;
        return Err(RecognitionError::Asr(error));
    }
    let mut accumulator = AsrTranscriptAccumulator::default();
    // Long recordings take longer to recognize: allow a fifth of their length
    // on top of the base wait.
    let extra = (total_ms / 5).min(FILE_FINAL_EXTRA_CAP_MS);
    let deadline = Instant::now() + Duration::from_millis(FILE_FINAL_WAIT_MS + extra);
    let mut last_final_at: Option<Instant> = None;
    let failure = loop {
        let wait_until = last_final_at.map_or(deadline, |at| deadline.min(at + FILE_FINAL_QUIET));
        match tokio::time::timeout_at(wait_until, event_rx.recv()).await {
            Ok(Some(AsrEvent::Interim { text })) => {
                accumulator.push_interim(&text);
            }
            Ok(Some(AsrEvent::Final { text, .. })) => {
                accumulator.push_final(&text);
                last_final_at = Some(Instant::now());
            }
            Ok(Some(AsrEvent::Error { code, message })) => {
                break Some(RecognitionError::Service { code, message });
            }
            Ok(Some(AsrEvent::Closed { .. })) | Ok(None) | Err(_) => break None,
        }
    };
    asr.abort().await;
    if let Some(failure) = failure {
        return Err(failure);
    }
    if accumulator.final_transcript().trim().is_empty() {
        return Err(RecognitionError::Empty);
    }
    Ok(accumulator.final_transcript())
}

impl DictationCoordinator {
    /// Loads the hot-word glossary; an unreadable database yields no words.
    async fn hot_words(&self) -> Vec<String> {
        let db = self.inner.db.clone();
        match run_blocking(move || db.all_hot_words()).await {
            Ok(words) => words.unwrap_or_default(),
            Err(err) => {
                tracing::warn!(error = %err, "Hot words could not be loaded; continuing without them");
                Vec::new()
            }
        }
    }

    /// Polishes or translates recognized text. When the text service fails the
    /// raw text is kept as the result and the record is marked as failed.
    async fn post_process(
        &self,
        settings: &Settings,
        mode: Mode,
        raw_text: &str,
        context: Option<&str>,
        hot_words: &[String],
    ) -> Processed {
        let llm = read_cell(&self.inner.llm);
        let config = &settings.llm;
        let mut processed = Processed {
            mode,
            text: raw_text.to_string(),
            source_text: None,
            polish_applied: false,
            status: HistoryStatus::Success,
            failure_code: None,
            failure_retryable: false,
        };
        let failure_code = match mode {
            Mode::Dictate if settings.polish_enabled && llm_configured(config) => "polishFailed",
            Mode::Translate => "translateFailed",
            Mode::Dictate => {
                processed.text = apply_punctuation_mode(raw_text, settings.punctuation_mode);
                return processed;
            }
        };
        let outcome = match mode {
            Mode::Translate => {
                llm.translate(
                    config,
                    raw_text,
                    &settings.target_language,
                    hot_words,
                    context,
                )
                .await
            }
            _ => llm.polish(config, raw_text, hot_words, context).await,
        };
        match outcome {
            Ok(text) if !text.trim().is_empty() => {
                processed.text = text;
                processed.polish_applied = mode == Mode::Dictate;
            }
            Ok(_) => {
                tracing::warn!(code = failure_code, "Text service returned an empty result");
                processed.status = HistoryStatus::Failed;
                processed.failure_code = Some(failure_code.to_string());
                processed.failure_retryable = true;
            }
            Err(error) => {
                tracing::warn!(
                    code = %error.code(),
                    message = %error.to_string(),
                    "Text service request failed"
                );
                processed.status = HistoryStatus::Failed;
                processed.failure_code = Some(failure_code.to_string());
                processed.failure_retryable = error.retryable();
            }
        }
        if mode == Mode::Dictate {
            processed.text = apply_punctuation_mode(&processed.text, settings.punctuation_mode);
        }
        processed
    }

    /// Hands the result to the paste sink (only successfully processed text).
    async fn deliver(
        &self,
        settings: &Settings,
        processed: &Processed,
        target: &TargetSnapshot,
    ) -> Option<crate::platform::PasteOutcome> {
        if processed.status != HistoryStatus::Success {
            return None;
        }
        let sink = self.paste_sink();
        Some(sink.deliver_text(&processed.text, target, settings).await)
    }

    /// Everything after the recording: text processing, storage and delivery.
    #[allow(clippy::too_many_arguments)]
    async fn complete(
        &self,
        settings: &Settings,
        req: &StartDictationReq,
        session_id: &str,
        target: &TargetSnapshot,
        outcome: &CaptureOutcome,
        mute_error: Option<String>,
    ) -> AppResult<()> {
        let failure_notice = match &outcome.termination {
            Termination::AsrFailed { code, message, .. } => {
                self.record_error(&format!("{code}: {message}"));
                Some(notice("asrFailed", FeedbackLevel::Error, 5000))
            }
            Termination::ReconnectFailed { message } => {
                self.record_error(message);
                Some(notice("reconnectFailed", FeedbackLevel::Warning, 5000))
            }
            Termination::MicFailed { message, .. } => {
                self.record_error(message);
                Some(notice("micUnavailable", FeedbackLevel::Warning, 5000))
            }
            Termination::MaxDuration => Some(notice("maxDuration", FeedbackLevel::Info, 5000)),
            Termination::Stop | Termination::Cancel | Termination::ConnectFailed { .. } => None,
            Termination::PreConnectOverflow => None,
        };
        if outcome.transcript.is_empty() {
            remove_recording(outcome.wav_path.as_deref());
            // No speech at all: only a clean stop or the time limit is a normal
            // ending; everything else is reported as the failure it was.
            let failed = !matches!(
                outcome.termination,
                Termination::Stop | Termination::MaxDuration
            );
            let feedback = mute_error
                .map(|_| notice("muteRestoreFailed", FeedbackLevel::Error, 0))
                .unwrap_or_else(|| {
                    if failed {
                        failure_notice
                            .unwrap_or_else(|| notice("asrFailed", FeedbackLevel::Error, 5000))
                    } else {
                        notice("noSpeech", FeedbackLevel::Info, 2500)
                    }
                });
            let phase = if failed {
                DictationPhase::Failed
            } else {
                DictationPhase::Done
            };
            self.publish_terminal(phase, Some(feedback), |state| {
                state.transcript.clear();
                state.result = None;
                state.paste = None;
            })?;
            self.update_diagnostics(|diagnostics| diagnostics.pending_audio_bytes = 0);
            return Ok(());
        }

        let hot_words = self.hot_words().await;
        let context = trimmed_context(req.context.as_deref());
        let processed = self
            .post_process(settings, req.mode, &outcome.transcript, context, &hot_words)
            .await;
        let delivered = if req.source == DictationSource::Onboarding {
            None
        } else {
            self.deliver(settings, &processed, target).await
        };

        // The first applicable notice wins: muted audio that could not be
        // restored outranks everything else.
        let feedback = mute_error
            .map(|_| notice("muteRestoreFailed", FeedbackLevel::Error, 0))
            .or(failure_notice)
            .or_else(|| {
                (processed.status == HistoryStatus::Failed)
                    .then(|| notice("llmFailed", FeedbackLevel::Warning, 5000))
            })
            .or_else(|| {
                paste_fallback(settings, delivered.as_ref().map(|outcome| &outcome.result))
            });

        let record = NewHistoryRecord {
            // The record carries the session id, so the recording
            // `<session id>.wav` and the history row share one identity.
            id: session_id.to_string(),
            created_at: Utc::now().timestamp_millis(),
            mode: processed.mode,
            source_text: outcome.transcript.clone(),
            result_text: processed.text.clone(),
            target_language: (processed.mode == Mode::Translate)
                .then(|| settings.target_language.clone()),
            context_text: context.map(str::to_string),
            app_name: delivered
                .as_ref()
                .and_then(|outcome| outcome.app_name.clone())
                .or_else(|| target.app_name.clone()),
            duration_ms: outcome.recorded_ms as i64,
            char_count: character_count(&processed.text),
            polish_applied: processed.polish_applied,
            status: processed.status,
            failure_code: processed.failure_code.clone(),
            failure_retryable: processed.failure_retryable,
            audio_file: outcome
                .wav_path
                .as_ref()
                .and_then(|path| relative_audio_path(&self.inner.paths, path)),
            audio_save_failed: outcome.wav_error.is_some(),
        };
        let retention = settings.history_retention;
        let stored = {
            let db = self.inner.db.clone();
            run_blocking(move || db.insert_history_with_usage(&record, retention)).await
        };
        match stored {
            Ok(Ok(expired)) => self.inner.paths.remove_audio_files(&expired),
            Ok(Err(err)) => tracing::error!(
                code = %err.code,
                message = %err.message,
                "History record could not be saved"
            ),
            Err(err) => tracing::error!(error = %err, "History record could not be saved"),
        }

        let result = (processed.status == HistoryStatus::Success).then(|| DictationResult {
            kind: result_kind(processed.mode),
            text: processed.text.clone(),
        });
        let paste = delivered.as_ref().map(|outcome| outcome.result.clone());
        let transcript = outcome.transcript.clone();
        self.publish_terminal(DictationPhase::Done, feedback, |state| {
            state.transcript = transcript;
            state.result = result;
            state.paste = paste;
        })?;
        self.update_diagnostics(|diagnostics| diagnostics.pending_audio_bytes = 0);
        Ok(())
    }

    fn record_error(&self, message: &str) {
        self.update_diagnostics(|diagnostics| diagnostics.last_error = Some(message.to_string()));
    }

    fn publish_failure(
        &self,
        feedback: FeedbackNotice,
        update: impl FnOnce(&mut DictationState),
    ) -> AppResult<()> {
        self.publish_terminal(DictationPhase::Failed, Some(feedback), update)
            .map(|_| ())
    }

    /// Retry of a history record: re-run polish/translation, or recognize the
    /// saved recording again when no source text was stored.
    async fn run_retry(
        &self,
        settings: &Settings,
        history_id: &str,
        _session: &Active,
    ) -> AppResult<()> {
        let db = self.inner.db.clone();
        let id = history_id.to_string();
        let loaded = run_blocking(move || db.get_history(&id)).await;
        let detail = match loaded {
            Ok(Ok(detail)) => detail,
            Ok(Err(err)) => {
                tracing::warn!(
                    code = %err.code,
                    message = %err.message,
                    "History record for the retry could not be loaded"
                );
                return self.publish_failure(
                    notice("internal", FeedbackLevel::Error, 4000),
                    |state| {
                        state.session_id = Some(history_id.to_string());
                        state.result = None;
                        state.paste = None;
                    },
                );
            }
            Err(err) => {
                tracing::warn!(error = %err, "History record for the retry could not be loaded");
                return self.publish_failure(
                    notice("internal", FeedbackLevel::Error, 4000),
                    |state| {
                        state.session_id = Some(history_id.to_string());
                        state.result = None;
                        state.paste = None;
                    },
                );
            }
        };
        let item = detail.item;
        let mode = item.mode;
        let plan = match retry_plan(
            &item,
            detail.audio_path.as_deref(),
            &self.inner.paths,
            settings,
        ) {
            Ok(plan) => plan,
            Err(feedback) => {
                return self.fail_start(history_id, mode, DictationSource::Card, feedback);
            }
        };

        self.update_diagnostics(|diagnostics| *diagnostics = ConnectionDiagnostics::default());
        self.update_state(|state| {
            *state = DictationState::idle();
            state.session_id = Some(history_id.to_string());
            state.mode = mode;
            state.phase = DictationPhase::Processing;
        })?;
        let snapshot = self.state_snapshot();
        self.notify(&snapshot);
        self.show_recorder();

        let outcome = match plan {
            RetryPlan::Text => {
                let hot_words = self.hot_words().await;
                self.post_process(
                    settings,
                    mode,
                    &item.source_text,
                    trimmed_context(item.context_text.as_deref()),
                    &hot_words,
                )
                .await
            }
            RetryPlan::Audio(path) => {
                let provider = read_cell(&self.inner.provider);
                match transcribe_wav_file(provider.as_ref(), &settings.asr, &path).await {
                    Ok(transcript) => {
                        let hot_words = self.hot_words().await;
                        let mut processed = self
                            .post_process(
                                settings,
                                mode,
                                &transcript,
                                trimmed_context(item.context_text.as_deref()),
                                &hot_words,
                            )
                            .await;
                        processed.source_text = Some(transcript);
                        processed
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Saved recording could not be recognized again");
                        return self.publish_failure(retry_failure_notice(&err), |state| {
                            state.result = None;
                            state.paste = None;
                        });
                    }
                }
            }
        };
        self.finish_retry(settings, history_id, mode, outcome).await
    }

    /// Stores the retried result and shows it in the recorder. The text is
    /// not typed into an application: by now the original target window is
    /// usually no longer the one the user works in.
    async fn finish_retry(
        &self,
        settings: &Settings,
        history_id: &str,
        mode: Mode,
        processed: Processed,
    ) -> AppResult<()> {
        let success = processed.status == HistoryStatus::Success;
        let update = HistoryRetryUpdate {
            result_text: processed.text.clone(),
            char_count: character_count(&processed.text),
            polish_applied: processed.polish_applied,
            status: processed.status,
            failure_code: processed.failure_code.clone(),
            failure_retryable: processed.failure_retryable,
            source_text: processed.source_text.clone(),
        };
        let db = self.inner.db.clone();
        let id = history_id.to_string();
        let stored = run_blocking(move || db.update_history_retry_result(&id, &update)).await;
        match stored {
            Ok(Ok(_)) => {}
            Ok(Err(err)) => {
                tracing::error!(
                    code = %err.code,
                    message = %err.message,
                    "Retried history record could not be saved"
                );
                return self.publish_failure(
                    notice("internal", FeedbackLevel::Error, 4000),
                    |state| {
                        state.result = None;
                        state.paste = None;
                    },
                );
            }
            Err(err) => {
                tracing::error!(error = %err, "Retried history record could not be saved");
                return self.publish_failure(
                    notice("internal", FeedbackLevel::Error, 4000),
                    |state| {
                        state.result = None;
                        state.paste = None;
                    },
                );
            }
        }

        // No automatic insertion on retry (see `run_retry`); the paste sink
        // still receives the text so it can offer it for manual insertion.
        let mut delivery_settings = settings.clone();
        delivery_settings.auto_paste = false;
        let paste = if success {
            let sink = self.paste_sink();
            let target = TargetSnapshot::default();
            Some(
                sink.deliver_text(&processed.text, &target, &delivery_settings)
                    .await
                    .result,
            )
        } else {
            None
        };
        let feedback = (!success).then(|| notice("llmFailed", FeedbackLevel::Warning, 5000));
        let result = success.then(|| DictationResult {
            kind: result_kind(mode),
            text: processed.text.clone(),
        });
        self.publish_terminal(DictationPhase::Done, feedback, |state| {
            state.mode = mode;
            state.session_id = Some(history_id.to_string());
            state.result = result;
            state.paste = paste;
        })?;
        Ok(())
    }
}

/// Notice for a failed re-recognition.
fn retry_failure_notice(error: &RecognitionError) -> FeedbackNotice {
    match error {
        RecognitionError::NoAudio | RecognitionError::Audio(_) | RecognitionError::Empty => {
            notice("audioEmpty", FeedbackLevel::Info, 2500)
        }
        RecognitionError::NotConfigured => {
            notice("notConfigured", FeedbackLevel::ActionRequired, 6000)
        }
        RecognitionError::Asr(AsrError::Connect { .. })
        | RecognitionError::Asr(AsrError::InvalidUrl(_)) => {
            notice("networkError", FeedbackLevel::Error, 4000)
        }
        RecognitionError::Asr(_) | RecognitionError::Service { .. } => {
            notice("asrFailed", FeedbackLevel::Error, 4000)
        }
    }
}

/* -------------------------------------------------------------------------- */
/* Tests                                                                      */
/* -------------------------------------------------------------------------- */

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::create_test_temp_dir;
    use crate::platform::PasteOutcome;
    use crate::types::{ListHistoryReq, MicTestUpdatePayload, ModeFilter};
    use std::sync::atomic::AtomicUsize;

    /* ------------------------------ doubles ----------------------------- */

    #[derive(Debug, Clone)]
    enum LlmReply {
        Text(String),
        Fail(LlmError),
    }

    /// Audio starter double. Every started capture owns an unbounded channel
    /// the test feeds with `CaptureEvent`s; `stop` writes the recording file
    /// and reports `Stopped`, like the real capture does.
    #[derive(Default)]
    struct MockAudio {
        sender: Mutex<Option<mpsc::UnboundedSender<CaptureEvent>>>,
        fail_code: Mutex<Option<&'static str>>,
        last_wav_path: Mutex<Option<PathBuf>>,
        starts: AtomicUsize,
    }

    impl MockAudio {
        fn starts(&self) -> usize {
            self.starts.load(Ordering::SeqCst)
        }

        fn set_failure(&self, code: &'static str) {
            *self.fail_code.lock().unwrap() = Some(code);
        }

        /// Queues one 40 ms frame; `false` when the capture is gone.
        fn try_push_frame(&self, marker: i16, level: f32) -> bool {
            match self.sender.lock().unwrap().as_ref() {
                Some(sender) => sender.send(frame(marker, level)).is_ok(),
                None => false,
            }
        }

        fn push_frame(&self, marker: i16, level: f32) {
            assert!(
                self.try_push_frame(marker, level),
                "audio capture is not running"
            );
        }

        fn recording_path(&self) -> Option<PathBuf> {
            self.last_wav_path.lock().unwrap().clone()
        }
    }

    struct MockSource {
        receiver: mpsc::UnboundedReceiver<CaptureEvent>,
        sender: mpsc::UnboundedSender<CaptureEvent>,
        stopped: Arc<AtomicBool>,
        wav_path: Option<PathBuf>,
    }

    #[async_trait]
    impl AudioSource for MockSource {
        async fn recv(&mut self) -> Option<CaptureEvent> {
            self.receiver.recv().await
        }

        fn stop(&self) {
            if self.stopped.swap(true, Ordering::SeqCst) {
                return;
            }
            let (wav_path, wav_error) = match &self.wav_path {
                Some(path) => match write_test_wav(path, &[0; FRAME_SAMPLES]) {
                    Ok(()) => (Some(path.clone()), None),
                    Err(err) => (None, Some(err)),
                },
                None => (None, None),
            };
            let _ = self.sender.send(CaptureEvent::Stopped {
                wav_path,
                wav_error,
            });
        }
    }

    #[async_trait]
    impl AudioStarter for MockAudio {
        async fn start(&self, params: CaptureParams) -> Result<Box<dyn AudioSource>, DeviceError> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            if let Some(code) = *self.fail_code.lock().unwrap() {
                let message = format!("simulated microphone failure ({code})");
                return Err(match code {
                    "notFound" => DeviceError::NotFound(message),
                    _ => DeviceError::Unavailable(message),
                });
            }
            let (sender, receiver) = mpsc::unbounded_channel();
            *self.sender.lock().unwrap() = Some(sender.clone());
            *self.last_wav_path.lock().unwrap() = params.wav_path.clone();
            Ok(Box::new(MockSource {
                receiver,
                sender,
                stopped: Arc::new(AtomicBool::new(false)),
                wav_path: params.wav_path,
            }))
        }
    }

    /// One established connection of the speech service double.
    struct ConnectionLog {
        events: AsrEventSender,
        frames: Vec<Vec<i16>>,
        finished: bool,
        aborted: bool,
    }

    #[derive(Default)]
    struct AsrLog {
        connects: AtomicUsize,
        connections: Mutex<Vec<ConnectionLog>>,
        /// Final result the service sends when `finish` arrives.
        finish_text: Mutex<Option<String>>,
    }

    impl AsrLog {
        fn connects(&self) -> usize {
            self.connects.load(Ordering::SeqCst)
        }

        fn open(&self, events: AsrEventSender) -> usize {
            let mut connections = self.connections.lock().unwrap();
            connections.push(ConnectionLog {
                events,
                frames: Vec::new(),
                finished: false,
                aborted: false,
            });
            connections.len() - 1
        }

        fn frame_count(&self, index: usize) -> usize {
            self.connections.lock().unwrap()[index].frames.len()
        }

        /// Connections the provider has established so far.
        fn connection_count(&self) -> usize {
            self.connections.lock().unwrap().len()
        }

        /// First sample of every frame received on a connection, in order.
        fn markers(&self, index: usize) -> Vec<i16> {
            self.connections.lock().unwrap()[index]
                .frames
                .iter()
                .map(|frame| frame.first().copied().unwrap_or(-1))
                .collect()
        }

        /// First sample of every frame received on a connection, in order;
        /// empty while the connection does not exist yet.
        fn markers_if_any(&self, index: usize) -> Vec<i16> {
            self.connections
                .lock()
                .unwrap()
                .get(index)
                .map(|connection| {
                    connection
                        .frames
                        .iter()
                        .map(|frame| frame.first().copied().unwrap_or(-1))
                        .collect()
                })
                .unwrap_or_default()
        }

        fn frames(&self, index: usize) -> Vec<Vec<i16>> {
            self.connections.lock().unwrap()[index].frames.clone()
        }

        fn emit(&self, index: usize, event: AsrEvent) {
            let _ = self.connections.lock().unwrap()[index].events.send(event);
        }

        fn set_finish_text(&self, text: &str) {
            *self.finish_text.lock().unwrap() = Some(text.to_string());
        }

        fn finished(&self, index: usize) -> bool {
            self.connections.lock().unwrap()[index].finished
        }

        fn aborted(&self, index: usize) -> bool {
            self.connections.lock().unwrap()[index].aborted
        }
    }

    struct MockAsr {
        log: Arc<AsrLog>,
        fail_connect: AtomicBool,
        connect_delay: Mutex<Duration>,
    }

    impl MockAsr {
        fn new(log: Arc<AsrLog>) -> Self {
            Self {
                log,
                fail_connect: AtomicBool::new(false),
                connect_delay: Mutex::new(Duration::ZERO),
            }
        }

        fn set_connect_delay(&self, delay: Duration) {
            *self.connect_delay.lock().unwrap() = delay;
        }

        fn set_connect_failure(&self, failing: bool) {
            self.fail_connect.store(failing, Ordering::SeqCst);
        }
    }

    #[async_trait]
    impl AsrProvider for MockAsr {
        fn id(&self) -> &'static str {
            "mock-asr"
        }

        async fn connect(
            &self,
            _config: &AsrConfig,
            events: AsrEventSender,
        ) -> Result<Box<dyn AsrSession>, AsrError> {
            self.log.connects.fetch_add(1, Ordering::SeqCst);
            let delay = *self.connect_delay.lock().unwrap();
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            if self.fail_connect.load(Ordering::SeqCst) {
                return Err(AsrError::Connect {
                    code: "refused".to_string(),
                    message: "connection refused by the test double".to_string(),
                });
            }
            Ok(Box::new(MockSession {
                log: Arc::clone(&self.log),
                index: self.log.open(events),
            }))
        }
    }

    struct MockSession {
        log: Arc<AsrLog>,
        index: usize,
    }

    #[async_trait]
    impl AsrSession for MockSession {
        async fn send_audio(&mut self, pcm: &[i16]) -> Result<(), AsrError> {
            self.log.connections.lock().unwrap()[self.index]
                .frames
                .push(pcm.to_vec());
            Ok(())
        }

        async fn finish(&mut self) -> Result<(), AsrError> {
            self.log.connections.lock().unwrap()[self.index].finished = true;
            let text = self.log.finish_text.lock().unwrap().clone();
            if let Some(text) = text {
                self.log.emit(
                    self.index,
                    AsrEvent::Final {
                        text,
                        begin_ms: None,
                        end_ms: None,
                    },
                );
            }
            Ok(())
        }

        async fn abort(&mut self) {
            self.log.connections.lock().unwrap()[self.index].aborted = true;
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct LlmCall {
        service: &'static str,
        raw_text: String,
        target_language: Option<String>,
        hot_words: usize,
        context: Option<String>,
    }

    /// Text service double with scripted replies.
    #[derive(Default)]
    struct MockLlm {
        polish: Mutex<Option<LlmReply>>,
        translate: Mutex<Option<LlmReply>>,
        calls: Mutex<Vec<LlmCall>>,
    }

    impl MockLlm {
        fn set_polish(&self, reply: LlmReply) {
            *self.polish.lock().unwrap() = Some(reply);
        }

        fn set_translate(&self, reply: LlmReply) {
            *self.translate.lock().unwrap() = Some(reply);
        }

        fn calls(&self) -> Vec<LlmCall> {
            self.calls.lock().unwrap().clone()
        }
    }

    fn answer(script: &Mutex<Option<LlmReply>>) -> Result<String, LlmError> {
        match script.lock().unwrap().clone() {
            Some(LlmReply::Text(text)) => Ok(text),
            Some(LlmReply::Fail(error)) => Err(error),
            None => Err(LlmError::InvalidResponse(
                "no scripted reply for the text service".to_string(),
            )),
        }
    }

    #[async_trait]
    impl LlmRunner for MockLlm {
        async fn polish(
            &self,
            _config: &LlmConfig,
            raw_text: &str,
            hot_words: &[String],
            context: Option<&str>,
        ) -> Result<String, LlmError> {
            self.calls.lock().unwrap().push(LlmCall {
                service: "polish",
                raw_text: raw_text.to_string(),
                target_language: None,
                hot_words: hot_words.len(),
                context: context.map(str::to_string),
            });
            answer(&self.polish)
        }

        async fn translate(
            &self,
            _config: &LlmConfig,
            raw_text: &str,
            target_language: &str,
            hot_words: &[String],
            context: Option<&str>,
        ) -> Result<String, LlmError> {
            self.calls.lock().unwrap().push(LlmCall {
                service: "translate",
                raw_text: raw_text.to_string(),
                target_language: Some(target_language.to_string()),
                hot_words: hot_words.len(),
                context: context.map(str::to_string),
            });
            answer(&self.translate)
        }
    }

    /// Paste sink double: remembers every delivery and reports a fixed status.
    struct RecordingPasteSink {
        status: PasteStatus,
        code: &'static str,
        /// Delivered text and whether automatic insertion was requested.
        deliveries: Mutex<Vec<(String, bool)>>,
    }

    impl RecordingPasteSink {
        fn new(status: PasteStatus, code: &'static str) -> Self {
            Self {
                status,
                code,
                deliveries: Mutex::new(Vec::new()),
            }
        }

        fn texts(&self) -> Vec<String> {
            self.deliveries
                .lock()
                .unwrap()
                .iter()
                .map(|(text, _)| text.clone())
                .collect()
        }
    }

    #[async_trait]
    impl PasteSink for RecordingPasteSink {
        fn capture_target(&self) -> TargetSnapshot {
            TargetSnapshot {
                handle: Some("0x00010001".to_string()),
                app_name: Some("Editor".to_string()),
                window_title: Some("Notes".to_string()),
                ..TargetSnapshot::default()
            }
        }

        async fn deliver_text(
            &self,
            text: &str,
            _target: &TargetSnapshot,
            settings: &Settings,
        ) -> PasteOutcome {
            self.deliveries
                .lock()
                .unwrap()
                .push((text.to_string(), settings.auto_paste));
            PasteOutcome {
                result: PasteResult {
                    status: self.status,
                    code: self.code.to_string(),
                },
                app_name: Some("Editor".to_string()),
            }
        }
    }

    #[derive(Default)]
    struct RecordingMuter {
        muted: AtomicUsize,
        restored: AtomicUsize,
        fail_restore: AtomicBool,
    }

    impl AudioMuter for RecordingMuter {
        fn mute_others(&self) -> Result<(), String> {
            self.muted.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn restore_all(&self) -> Result<(), String> {
            self.restored.fetch_add(1, Ordering::SeqCst);
            if self.fail_restore.load(Ordering::SeqCst) {
                Err("simulated restore failure".to_string())
            } else {
                Ok(())
            }
        }
    }

    /// Notifier double: every published snapshot with its (simulated) time.
    #[derive(Default)]
    struct RecordingNotifier {
        states: Mutex<Vec<(Instant, DictationState)>>,
        shows: AtomicUsize,
    }

    impl DictationNotifier for RecordingNotifier {
        fn emit_state(&self, snapshot: &DictationState) {
            self.states
                .lock()
                .unwrap()
                .push((Instant::now(), snapshot.clone()));
        }

        fn show_recorder(&self) {
            self.shows.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl RecordingNotifier {
        fn shows(&self) -> usize {
            self.shows.load(Ordering::SeqCst)
        }

        fn phases(&self) -> Vec<DictationPhase> {
            self.states
                .lock()
                .unwrap()
                .iter()
                .map(|(_, state)| state.phase)
                .collect()
        }

        fn count_in_phase(&self, phase: DictationPhase) -> usize {
            self.states
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, state)| state.phase == phase)
                .count()
        }

        fn any_in_phase(
            &self,
            phase: DictationPhase,
            matches: impl Fn(&DictationState) -> bool,
        ) -> bool {
            self.states
                .lock()
                .unwrap()
                .iter()
                .any(|(_, state)| state.phase == phase && matches(state))
        }
    }

    /* ------------------------------ helpers ----------------------------- */

    fn frame(marker: i16, level: f32) -> CaptureEvent {
        CaptureEvent::Frame(PcmFrame {
            samples: vec![marker; FRAME_SAMPLES],
            level,
        })
    }

    fn start_request(mode: Mode) -> StartDictationReq {
        StartDictationReq {
            mode,
            context: None,
            source: DictationSource::Card,
        }
    }

    fn final_event(text: &str) -> AsrEvent {
        AsrEvent::Final {
            text: text.to_string(),
            begin_ms: None,
            end_ms: None,
        }
    }

    /// Configured for both services (placeholders only), no sounds and no
    /// muting, no polish, live transcript visible.
    fn base_settings() -> Settings {
        Settings {
            asr: AsrConfig {
                url: "wss://asr.example.test/ws".to_string(),
                user_id: "unit-test-user".to_string(),
                token: "unit-test-token".to_string(),
            },
            llm: LlmConfig {
                base_url: "https://llm.example.test/v1".to_string(),
                api_key: "unit-test-key".to_string(),
                polish_model: "unit-test-model".to_string(),
                translate_model: String::new(),
            },
            polish_enabled: false,
            show_live_transcript: true,
            interaction_sounds: false,
            mute_other_audio: false,
            ..Settings::default()
        }
    }

    fn unconfigured_settings() -> Settings {
        let mut settings = base_settings();
        settings.asr = AsrConfig::default();
        settings.llm = LlmConfig::default();
        settings
    }

    fn history_record(
        id: &str,
        mode: Mode,
        source_text: &str,
        result_text: &str,
    ) -> NewHistoryRecord {
        NewHistoryRecord {
            id: id.to_string(),
            created_at: 0,
            mode,
            source_text: source_text.to_string(),
            result_text: result_text.to_string(),
            target_language: (mode == Mode::Translate).then(|| "en".to_string()),
            context_text: None,
            app_name: None,
            duration_ms: 0,
            char_count: source_text.chars().count() as i64,
            polish_applied: false,
            status: HistoryStatus::Failed,
            failure_code: Some("polishFailed".to_string()),
            failure_retryable: true,
            audio_file: None,
            audio_save_failed: false,
        }
    }

    /// Writes a 16 kHz mono 16-bit WAV file (the recording format).
    fn write_test_wav(path: &Path, samples: &[i16]) -> Result<(), String> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: TARGET_SAMPLE_RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).map_err(|err| err.to_string())?;
        for sample in samples {
            writer
                .write_sample(*sample)
                .map_err(|err| err.to_string())?;
        }
        writer.finalize().map_err(|err| err.to_string())?;
        Ok(())
    }

    /// Advances the (paused) clock until `ready` holds; `false` at `limit`.
    async fn eventually(limit: Duration, mut ready: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + limit;
        while !ready() {
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        true
    }

    struct Harness {
        coordinator: DictationCoordinator,
        audio: Arc<MockAudio>,
        asr_log: Arc<AsrLog>,
        asr: Arc<MockAsr>,
        llm: Arc<MockLlm>,
        paste: Arc<RecordingPasteSink>,
        muter: Arc<RecordingMuter>,
        notifier: Arc<RecordingNotifier>,
        paths: AppPaths,
        db: Database,
    }

    impl Harness {
        fn new() -> Self {
            Self::with_paste_sink(Arc::new(RecordingPasteSink::new(
                PasteStatus::Pasted,
                "pasted",
            )))
        }

        fn with_paste_sink(paste: Arc<RecordingPasteSink>) -> Self {
            let base = create_test_temp_dir("voicedictation_dictation_test");
            let paths = AppPaths::from_root(&base).expect("create test paths");
            let db = Database::open(&paths.db_path).expect("open test database");
            let audio = Arc::new(MockAudio::default());
            let asr_log = Arc::new(AsrLog::default());
            let asr = Arc::new(MockAsr::new(Arc::clone(&asr_log)));
            let llm = Arc::new(MockLlm::default());
            let muter = Arc::new(RecordingMuter::default());
            let notifier = Arc::new(RecordingNotifier::default());
            let coordinator = DictationCoordinator::new(
                paths.clone(),
                db.clone(),
                Arc::new(MicTestController::default()),
                Arc::new(RwLock::new(DictationState::idle())),
                Arc::new(RwLock::new(ConnectionDiagnostics::default())),
            );
            coordinator.set_provider(Arc::clone(&asr) as Arc<dyn AsrProvider>);
            let audio_starter: Arc<dyn AudioStarter> = audio.clone();
            let llm_runner: Arc<dyn LlmRunner> = llm.clone();
            coordinator.set_audio_starter(audio_starter);
            coordinator.set_llm_runner(llm_runner);
            coordinator.set_paste_sink(Arc::clone(&paste) as Arc<dyn PasteSink>);
            coordinator.set_audio_muter(Arc::clone(&muter) as Arc<dyn AudioMuter>);
            coordinator.set_notifier(Some(Arc::clone(&notifier) as Arc<dyn DictationNotifier>));
            Self {
                coordinator,
                audio,
                asr_log,
                asr,
                llm,
                paste,
                muter,
                notifier,
                paths,
                db,
            }
        }

        fn start(&self, settings: &Settings, mode: Mode) -> AppResult<()> {
            self.coordinator.start(settings, start_request(mode))
        }

        fn state(&self) -> DictationState {
            self.coordinator.state_snapshot()
        }

        fn feedback_code(&self) -> Option<String> {
            self.state().feedback.map(|feedback| feedback.code)
        }

        fn history_items(&self) -> Vec<HistoryItem> {
            self.db
                .list_history(&ListHistoryReq {
                    mode: ModeFilter::All,
                    query: String::new(),
                    cursor: None,
                    limit: 50,
                })
                .expect("list history")
                .items
        }

        async fn wait_recording(&self) {
            assert!(
                eventually(Duration::from_secs(5), || {
                    self.state().phase == DictationPhase::Recording
                })
                .await,
                "session never reached the recording phase: {:?}",
                self.state()
            );
        }

        async fn wait_idle(&self, limit: Duration) {
            assert!(
                eventually(limit, || !self.coordinator.is_busy()).await,
                "session did not end: {:?}",
                self.state()
            );
        }

        /// Starts a session, waits for the link and queues `markers` as frames.
        async fn record_frames(&self, settings: &Settings, mode: Mode, markers: &[i16]) {
            self.start(settings, mode).expect("start accepted");
            self.wait_recording().await;
            for marker in markers {
                self.audio.push_frame(*marker, 0.2);
            }
            let expected = markers.len();
            assert!(
                eventually(Duration::from_secs(5), || {
                    self.asr_log.frame_count(0) == expected
                })
                .await,
                "frames did not reach the speech service"
            );
        }

        fn session_recording(&self, state: &DictationState) -> PathBuf {
            self.paths.audio_dir.join(format!(
                "{}.wav",
                state.session_id.clone().expect("session id")
            ))
        }
    }

    /* ------------------------------- tests ------------------------------ */

    #[tokio::test(start_paused = true)]
    async fn start_without_asr_configuration_fails_without_opening_the_microphone() {
        let h = Harness::new();
        let mut settings = unconfigured_settings();
        settings.asr = AsrConfig::default();

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_idle(Duration::from_secs(2)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(
            state.feedback.as_ref().map(|f| f.code.as_str()),
            Some("notConfigured")
        );
        assert_eq!(
            state.feedback.as_ref().map(|f| f.level),
            Some(FeedbackLevel::ActionRequired)
        );
        assert!(state.result.is_none());
        assert_eq!(h.audio.starts(), 0);
        assert_eq!(h.asr_log.connects(), 0);
        assert_eq!(h.notifier.shows(), 1, "the recorder must show the reason");
        assert!(!h.coordinator.is_busy());
    }

    #[tokio::test(start_paused = true)]
    async fn translate_without_llm_configuration_fails_before_recording() {
        let h = Harness::new();
        let mut settings = unconfigured_settings();
        settings.asr = base_settings().asr;

        h.start(&settings, Mode::Translate).expect("start accepted");
        h.wait_idle(Duration::from_secs(2)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(h.feedback_code().as_deref(), Some("llmNotConfigured"));
        assert_eq!(h.audio.starts(), 0, "nothing must be recorded");
        assert_eq!(h.asr_log.connects(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_session_is_rejected_while_one_is_running() {
        let h = Harness::new();
        let settings = base_settings();

        h.start(&settings, Mode::Dictate).expect("first start");
        h.wait_recording().await;
        let rejected = h.start(&settings, Mode::Dictate).expect_err("second start");
        assert_eq!(rejected.code, ERROR_BUSY);
        assert_eq!(h.audio.starts(), 1);

        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;
        assert!(!h.coordinator.is_busy());
        assert_eq!(h.muter.muted.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn stop_and_cancel_without_a_session_are_no_ops() {
        let h = Harness::new();
        h.coordinator.stop().expect("stop");
        h.coordinator.cancel().expect("cancel");

        assert_eq!(h.state().phase, DictationPhase::Idle);
        assert!(!h.coordinator.is_busy());
        assert!(h.notifier.phases().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn recorded_audio_reaches_the_asr_in_order_and_the_result_is_stored_and_delivered() {
        let h = Harness::new();
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[7, 8, 9]).await;
        h.asr_log.emit(
            0,
            AsrEvent::Interim {
                text: "你好".to_string(),
            },
        );
        assert!(
            eventually(Duration::from_secs(2), || h.state().transcript == "你好").await,
            "interim text was not published: {:?}",
            h.state()
        );
        let live = h.state();
        assert!((live.level - 0.8).abs() < 1e-6, "level = {}", live.level);
        assert!(live.voice_active);
        let session_id = live.session_id.clone().expect("session id");

        h.asr_log.set_finish_text("你好世界。");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(state.feedback, None);
        assert_eq!(state.level, 0.0);
        assert!(!state.voice_active);
        assert_eq!(
            state.result,
            Some(DictationResult {
                kind: DictationResultKind::Dictation,
                text: "你好世界。".to_string(),
            })
        );
        assert_eq!(
            state.paste.map(|paste| paste.status),
            Some(PasteStatus::Pasted)
        );

        assert_eq!(h.asr_log.markers(0), vec![7, 8, 9]);
        assert!(h.asr_log.finished(0), "trailing silence must be requested");
        assert_eq!(h.paste.texts(), vec!["你好世界。".to_string()]);

        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, session_id);
        assert_eq!(items[0].mode, Mode::Dictate);
        assert_eq!(items[0].source_text, "你好世界。");
        assert_eq!(items[0].result_text, "你好世界。");
        assert_eq!(items[0].status, HistoryStatus::Success);
        assert!(!items[0].polish_applied);
        assert_eq!(items[0].failure_code, None);
        assert_eq!(items[0].app_name.as_deref(), Some("Editor"));
        assert!(items[0].has_audio);
        let stored = h.paths.audio_dir.join(format!("{session_id}.wav"));
        assert!(stored.is_file(), "recording must be kept");
        assert!(h.llm.calls().is_empty(), "polish is disabled");

        let phases = h.notifier.phases();
        let position = |phase| phases.iter().position(|seen| *seen == phase);
        let connecting = position(DictationPhase::Connecting).expect("connecting");
        let recording = position(DictationPhase::Recording).expect("recording");
        let processing = position(DictationPhase::Processing).expect("processing");
        assert!(connecting < recording && recording < processing);
        assert_eq!(phases.last(), Some(&DictationPhase::Done));
        assert_eq!(h.coordinator.diagnostics_snapshot().pending_audio_bytes, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn audio_captured_before_the_connection_is_sent_first_and_in_order() {
        let h = Harness::new();
        let settings = base_settings();
        h.asr.set_connect_delay(Duration::from_secs(2));

        h.start(&settings, Mode::Dictate).expect("start accepted");
        assert!(
            eventually(Duration::from_secs(1), || h.audio.starts() == 1).await,
            "capture did not start"
        );
        for marker in 1..=5 {
            h.audio.push_frame(marker, 0.2);
        }
        assert!(
            eventually(Duration::from_secs(1), || {
                h.state().phase == DictationPhase::Connecting
                    && h.coordinator.diagnostics_snapshot().pending_audio_bytes == 5 * FRAME_BYTES
            })
            .await,
            "queued audio was not accounted: {:?} / {:?}",
            h.state().phase,
            h.coordinator.diagnostics_snapshot()
        );

        h.wait_recording().await;
        assert_eq!(h.asr_log.markers(0), vec![1, 2, 3, 4, 5]);
        assert_eq!(h.coordinator.diagnostics_snapshot().pending_audio_bytes, 0);
        assert!(h
            .coordinator
            .diagnostics_snapshot()
            .last_connect_ms
            .is_some());

        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn pre_connect_buffer_overflow_fails_without_keeping_the_recording() {
        let h = Harness::new();
        let settings = base_settings();
        // The handshake never completes: the buffered audio grows past its limit.
        h.asr.set_connect_delay(Duration::from_secs(120));

        h.start(&settings, Mode::Dictate).expect("start accepted");
        assert!(
            eventually(Duration::from_secs(1), || h.audio.starts() == 1).await,
            "capture did not start"
        );
        let limit = SessionLimits::default().pre_connect_frames as i16;
        for marker in 0..=limit + 1 {
            h.audio.push_frame(marker, 0.2);
        }
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(h.feedback_code().as_deref(), Some("networkError"));
        assert!(state.result.is_none());
        let recording = h
            .audio
            .recording_path()
            .expect("capture was asked to record");
        assert!(!recording.exists(), "the recording must be removed");
        assert!(h.history_items().is_empty());
        assert!(h.coordinator.diagnostics_snapshot().last_error.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn connect_failures_are_retried_with_backoff_before_the_session_fails() {
        let h = Harness::new();
        let settings = base_settings();
        h.asr.set_connect_failure(true);

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_idle(Duration::from_secs(10)).await;

        let limits = SessionLimits::default();
        assert_eq!(h.asr_log.connects(), limits.reconnect_attempts as usize + 1);
        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(h.feedback_code().as_deref(), Some("networkError"));
        assert!(h.coordinator.diagnostics_snapshot().last_error.is_some());
        assert!(!h.audio.recording_path().unwrap().exists());
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_link_reconnects_and_replays_only_the_audio_since_the_last_final() {
        let h = Harness::new();
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[1, 2]).await;
        h.asr_log.emit(0, final_event("第一句"));
        assert!(
            eventually(Duration::from_secs(2), || h.state().transcript == "第一句").await,
            "final text was not published: {:?}",
            h.state()
        );
        for marker in [3, 4] {
            h.audio.push_frame(marker, 0.2);
        }
        assert!(eventually(Duration::from_secs(2), || h.asr_log.frame_count(0) == 4).await);

        // The server closes the socket without a final result for frames 3 and
        // 4. A real handshake needs time, so the reconnect stays observable.
        h.asr.set_connect_delay(Duration::from_millis(500));
        h.asr_log.emit(
            0,
            AsrEvent::Closed {
                reason: "dropped".to_string(),
            },
        );
        assert!(
            eventually(Duration::from_secs(2), || {
                h.state().phase == DictationPhase::Reconnecting
            })
            .await,
            "phase = {:?}",
            h.state().phase
        );
        let mut probe = String::new();
        let reestablished = eventually(Duration::from_secs(5), || {
            probe = format!(
                "connects={} connections={} markers_on_second={:?}",
                h.asr_log.connects(),
                h.asr_log.connection_count(),
                h.asr_log.markers_if_any(1)
            );
            // The connection counter grows before the handshake finishes,
            // so the second connection is checked before it is inspected.
            h.asr_log.connects() == 2
                && h.asr_log.connection_count() == 2
                && h.asr_log.frame_count(1) == 2
                && h.state().phase == DictationPhase::Recording
        })
        .await;
        assert!(
            reestablished,
            "the link was not re-established: {probe} state={:?}",
            h.state()
        );
        assert_eq!(
            h.asr_log.markers(1),
            vec![3, 4],
            "replay since the last final"
        );
        let diagnostics = h.coordinator.diagnostics_snapshot();
        assert_eq!(diagnostics.reconnect_count, 1);
        assert!(h.state().hints.network_unstable);
        assert!(!h.state().hints.reconnecting);
        assert!(h
            .notifier
            .any_in_phase(DictationPhase::Reconnecting, |state| {
                state.hints.reconnecting
            }));

        h.audio.push_frame(5, 0.2);
        h.asr_log.set_finish_text("第二句");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(state.feedback, None);
        assert_eq!(state.transcript, "第一句第二句");
        assert_eq!(
            state.result.map(|result| result.text),
            Some("第一句第二句".to_string())
        );
        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].source_text, "第一句第二句");
        assert_eq!(items[0].status, HistoryStatus::Success);
    }

    #[tokio::test(start_paused = true)]
    async fn an_exhausted_reconnect_keeps_the_text_and_reports_it() {
        let h = Harness::new();
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[1, 2]).await;
        h.asr_log.emit(0, final_event("保住的句子"));
        assert!(
            eventually(Duration::from_secs(2), || h.state().transcript
                == "保住的句子")
            .await
        );
        // From now on every connect attempt is refused.
        h.asr.set_connect_failure(true);
        h.asr_log.emit(
            0,
            AsrEvent::Closed {
                reason: "dropped".to_string(),
            },
        );

        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(h.feedback_code().as_deref(), Some("reconnectFailed"));
        assert_eq!(state.transcript, "保住的句子");
        assert_eq!(
            state.result.map(|result| result.text),
            Some("保住的句子".to_string())
        );
        assert_eq!(h.paste.texts(), vec!["保住的句子".to_string()]);
        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].source_text, "保住的句子");
    }

    #[tokio::test(start_paused = true)]
    async fn silence_ends_as_no_speech_and_removes_the_recording() {
        let h = Harness::new();
        let settings = base_settings();

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_recording().await;
        for _ in 0..3 {
            h.audio.push_frame(0, 0.0);
        }
        let session_id = h.state().session_id.clone().expect("session id");

        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(15)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(h.feedback_code().as_deref(), Some("noSpeech"));
        assert!(state.result.is_none());
        assert!(state.paste.is_none());
        assert!(!h.paths.audio_dir.join(format!("{session_id}.wav")).exists());
        assert!(h.history_items().is_empty());
        assert!(h.paste.texts().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_discards_the_recording_and_the_transcript() {
        let h = Harness::new();
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[1, 2]).await;
        h.asr_log.emit(
            0,
            AsrEvent::Interim {
                text: "临时结果".to_string(),
            },
        );
        assert!(
            eventually(Duration::from_secs(2), || h.state().transcript
                == "临时结果")
            .await
        );
        let recording = h.session_recording(&h.state());

        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Cancelled);
        let feedback = state.feedback.expect("feedback");
        assert_eq!(feedback.code, "cancelled");
        assert_eq!(feedback.auto_hide_ms, 1200);
        assert!(state.transcript.is_empty());
        assert!(state.result.is_none());
        assert!(!recording.exists(), "cancelled recordings are removed");
        assert!(h.asr_log.aborted(0), "the speech session must be aborted");
        assert!(
            !h.asr_log.finished(0),
            "cancel must not ask for a final result"
        );
        assert!(h.history_items().is_empty());
        assert!(h.paste.texts().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn polish_failure_keeps_the_raw_text_and_is_retryable() {
        let h = Harness::new();
        let mut settings = base_settings();
        settings.polish_enabled = true;
        h.llm.set_polish(LlmReply::Fail(LlmError::Timeout(
            "simulated timeout".to_string(),
        )));

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        h.asr_log.set_finish_text("没有润色的原文");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(h.feedback_code().as_deref(), Some("llmFailed"));
        assert_eq!(state.transcript, "没有润色的原文");
        assert!(state.result.is_none(), "a failed polish is not delivered");
        assert!(state.paste.is_none());
        assert!(h.paste.texts().is_empty());

        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].result_text, "没有润色的原文");
        assert_eq!(items[0].status, HistoryStatus::Failed);
        assert_eq!(items[0].failure_code.as_deref(), Some("polishFailed"));
        assert!(items[0].failure_retryable);
        assert_eq!(
            h.llm.calls(),
            vec![LlmCall {
                service: "polish",
                raw_text: "没有润色的原文".to_string(),
                target_language: None,
                hot_words: 0,
                context: None,
            }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn translate_uses_the_translate_service_and_stores_the_target_language() {
        let h = Harness::new();
        let settings = base_settings();
        h.llm
            .set_translate(LlmReply::Text("Hello world".to_string()));

        h.record_frames(&settings, Mode::Translate, &[1]).await;
        h.asr_log.set_finish_text("你好世界");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(
            state.result,
            Some(DictationResult {
                kind: DictationResultKind::Translation,
                text: "Hello world".to_string(),
            })
        );
        assert_eq!(state.transcript, "你好世界");
        assert_eq!(h.paste.texts(), vec!["Hello world".to_string()]);

        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].mode, Mode::Translate);
        assert_eq!(items[0].source_text, "你好世界");
        assert_eq!(items[0].result_text, "Hello world");
        assert_eq!(items[0].target_language.as_deref(), Some("en"));
        assert_eq!(items[0].status, HistoryStatus::Success);
        assert!(!items[0].polish_applied);
        assert_eq!(
            h.llm.calls(),
            vec![LlmCall {
                service: "translate",
                raw_text: "你好世界".to_string(),
                target_language: Some("en".to_string()),
                hot_words: 0,
                context: None,
            }]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn state_snapshots_are_limited_to_20_per_second() {
        let h = Harness::new();
        let settings = base_settings();

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_recording().await;
        // 40 ms frames (the real capture cadence) for two simulated seconds.
        for marker in 0..50 {
            assert!(h.audio.try_push_frame(marker, 0.3));
            tokio::time::sleep(Duration::from_millis(40)).await;
        }

        let emitted = h.notifier.count_in_phase(DictationPhase::Recording);
        assert!(
            emitted <= 43,
            "{emitted} recording snapshots in two seconds exceed the 20 Hz limit"
        );
        assert!(emitted >= 35, "only {emitted} snapshots were published");

        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_limit_stops_the_session_and_keeps_the_transcript() {
        let h = Harness::new();
        let settings = base_settings();
        h.coordinator.set_limits(SessionLimits {
            max_duration_ms: 1000,
            duration_warning_ms: 500,
            ..SessionLimits::default()
        });
        h.asr_log.set_finish_text("时间到");

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_recording().await;
        for _ in 0..80 {
            if !h.coordinator.is_busy() {
                break;
            }
            let _ = h.audio.try_push_frame(1, 0.3);
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        let feedback = state.feedback.expect("feedback");
        assert_eq!(feedback.code, "maxDuration");
        assert_eq!(feedback.auto_hide_ms, 5000);
        assert_eq!(
            state.result.map(|result| result.text),
            Some("时间到".to_string())
        );
        assert!(h.notifier.any_in_phase(DictationPhase::Recording, |state| {
            state.hints.duration_warning
        }));
        let items = h.history_items();
        assert_eq!(items.len(), 1);
        assert!(
            (1000..=1300).contains(&items[0].duration_ms),
            "duration = {}",
            items[0].duration_ms
        );
    }

    /// Pushes frames of one level for up to 7 seconds, or until the session ends.
    async fn record_constant_level(h: &Harness, level: f32) {
        h.start(&base_settings(), Mode::Dictate)
            .expect("start accepted");
        h.wait_recording().await;
        for _ in 0..170 {
            if !h.coordinator.is_busy() {
                break;
            }
            let _ = h.audio.try_push_frame(1, level);
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let _ = h.coordinator.cancel();
    }

    #[tokio::test(start_paused = true)]
    async fn the_quiet_hint_appears_when_only_the_microphone_noise_floor_arrives() {
        // Level 0.13 is the noise floor of the notebook microphone array the
        // first version was tested with (about −52 dBFS per channel). With the
        // old threshold of 0.02 the hint could never appear on that machine.
        let h = Harness::new();
        record_constant_level(&h, 0.13).await;
        assert!(
            h.notifier.any_in_phase(DictationPhase::Recording, |state| {
                state.hints.quiet_voice
            }),
            "the quiet hint was never published"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_quiet_hint_stays_away_for_speech() {
        // Level 0.3 is speech of about −42 dBFS with no transcript yet.
        let h = Harness::new();
        record_constant_level(&h, 0.3).await;
        assert!(
            !h.notifier.any_in_phase(DictationPhase::Recording, |state| {
                state.hints.quiet_voice
            }),
            "the quiet hint was published during speech"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn retry_re_runs_polish_for_a_record_with_source_text() {
        let h = Harness::new();
        let mut settings = base_settings();
        settings.polish_enabled = true;
        h.db.insert_history_with_usage(
            &history_record("retry-text", Mode::Dictate, "原文内容", "原文内容"),
            HistoryRetention::Forever,
        )
        .expect("insert history");
        h.llm.set_polish(LlmReply::Text("润色后的内容".to_string()));

        h.coordinator
            .retry(&settings, "retry-text".to_string())
            .expect("retry accepted");
        h.wait_idle(Duration::from_secs(5)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(state.session_id.as_deref(), Some("retry-text"));
        assert_eq!(state.feedback, None);
        assert_eq!(
            state.result.map(|result| result.text),
            Some("润色后的内容".to_string())
        );
        assert_eq!(
            h.asr_log.connects(),
            0,
            "the recording is not recognized again"
        );
        assert_eq!(h.audio.starts(), 0);

        let item = h.db.get_history("retry-text").expect("load").item;
        assert_eq!(item.source_text, "原文内容");
        assert_eq!(item.result_text, "润色后的内容");
        assert_eq!(item.status, HistoryStatus::Success);
        assert!(item.polish_applied);
        assert_eq!(item.failure_code, None);
        assert!(!item.failure_retryable);
        assert_eq!(h.paste.texts(), vec!["润色后的内容".to_string()]);
        assert!(
            !h.paste.deliveries.lock().unwrap()[0].1,
            "no automatic insertion on retry"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn retry_recognizes_the_saved_recording_when_no_source_text_exists() {
        let h = Harness::new();
        let settings = base_settings();
        let mut record = history_record("retry-audio", Mode::Dictate, "", "");
        record.audio_file = Some("audio/retry-audio.wav".to_string());
        // Two full frames plus a partial tail that must be padded to 40 ms.
        let samples = vec![100i16; FRAME_SAMPLES * 2 + 100];
        write_test_wav(&h.paths.audio_dir.join("retry-audio.wav"), &samples)
            .expect("write recording");
        h.db.insert_history_with_usage(&record, HistoryRetention::Forever)
            .expect("insert history");
        h.asr_log.set_finish_text("重新识别的文字");

        h.coordinator
            .retry(&settings, "retry-audio".to_string())
            .expect("retry accepted");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(h.feedback_code(), None);
        assert_eq!(
            state.result.map(|result| result.text),
            Some("重新识别的文字".to_string())
        );
        assert_eq!(h.asr_log.connects(), 1);
        let frames = h.asr_log.frames(0);
        assert_eq!(frames.len(), 3, "two full frames and the padded tail");
        assert!(frames.iter().all(|frame| frame.len() == FRAME_SAMPLES));
        assert!(frames[2][..100].iter().all(|sample| *sample == 100));
        assert!(frames[2][100..].iter().all(|sample| *sample == 0));
        assert!(h.asr_log.finished(0));

        let item = h.db.get_history("retry-audio").expect("load").item;
        assert_eq!(item.source_text, "重新识别的文字");
        assert_eq!(item.result_text, "重新识别的文字");
        assert_eq!(item.status, HistoryStatus::Success);
        assert_eq!(item.failure_code, None);
    }

    #[tokio::test(start_paused = true)]
    async fn retry_without_recording_reports_the_missing_audio() {
        let h = Harness::new();
        let settings = base_settings();
        h.db.insert_history_with_usage(
            &history_record("retry-missing", Mode::Dictate, "", ""),
            HistoryRetention::Forever,
        )
        .expect("insert history");

        h.coordinator
            .retry(&settings, "retry-missing".to_string())
            .expect("retry accepted");
        h.wait_idle(Duration::from_secs(5)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(h.feedback_code().as_deref(), Some("audioEmpty"));
        assert_eq!(state.session_id.as_deref(), Some("retry-missing"));
        assert_eq!(h.asr_log.connects(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_microphone_test_cannot_start_during_a_session() {
        let h = Harness::new();
        let settings = base_settings();

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_recording().await;
        let rejected = h
            .coordinator
            .begin_mic_test(
                Arc::new(|_: MicTestUpdatePayload| {}),
                None,
                h.paths.audio_dir.join("mic-test.wav"),
            )
            .expect_err("microphone test must be refused");
        assert!(rejected.contains("dictation session"), "{rejected}");

        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_microphone_failure_is_reported_without_connecting_the_speech_service() {
        let h = Harness::new();
        let settings = base_settings();
        h.audio.set_failure("notFound");

        h.start(&settings, Mode::Dictate).expect("start accepted");
        h.wait_idle(Duration::from_secs(5)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        let feedback = state.feedback.expect("feedback");
        assert_eq!(feedback.code, "micUnavailable");
        assert_eq!(feedback.auto_hide_ms, 0);
        assert_eq!(h.asr_log.connects(), 0);
        assert_eq!(h.notifier.shows(), 1);
        let error = h
            .coordinator
            .diagnostics_snapshot()
            .last_error
            .expect("diagnostics entry");
        assert!(error.contains("microphone unavailable"), "{error}");
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_from_the_speech_service_fails_the_session() {
        let h = Harness::new();
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        h.asr_log.emit(
            0,
            AsrEvent::Error {
                code: "-1".to_string(),
                message: "simulated authentication failure".to_string(),
            },
        );

        h.wait_idle(Duration::from_secs(5)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Failed);
        assert_eq!(h.feedback_code().as_deref(), Some("asrFailed"));
        assert!(state.result.is_none());
        assert!(h.history_items().is_empty());
        assert_eq!(
            h.coordinator.diagnostics_snapshot().last_error.as_deref(),
            Some("-1: simulated authentication failure")
        );
        assert!(!h.asr_log.finished(0));
    }

    #[tokio::test(start_paused = true)]
    async fn mute_restore_failure_is_reported_and_the_result_is_kept() {
        let h = Harness::new();
        let mut settings = base_settings();
        settings.mute_other_audio = true;
        h.muter.fail_restore.store(true, Ordering::SeqCst);

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        h.asr_log.set_finish_text("恢复失败也要保留");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        let feedback = state.feedback.expect("feedback");
        assert_eq!(feedback.code, "muteRestoreFailed");
        assert_eq!(feedback.auto_hide_ms, 0);
        assert_eq!(
            state.result.map(|result| result.text),
            Some("恢复失败也要保留".to_string())
        );
        assert_eq!(h.muter.muted.load(Ordering::SeqCst), 1);
        assert_eq!(h.muter.restored.load(Ordering::SeqCst), 1);
        assert_eq!(h.history_items().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn mute_failure_and_restore_run_once_per_session_when_enabled() {
        let h = Harness::new();
        let mut settings = base_settings();
        settings.mute_other_audio = true;

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        assert_eq!(h.muter.muted.load(Ordering::SeqCst), 1);
        assert_eq!(h.muter.restored.load(Ordering::SeqCst), 0);

        h.asr_log.set_finish_text("正常结束");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        assert_eq!(h.state().phase, DictationPhase::Done);
        assert_eq!(h.feedback_code(), None);
        assert_eq!(h.muter.muted.load(Ordering::SeqCst), 1);
        assert_eq!(h.muter.restored.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_paste_fallback_is_reported_when_insertion_was_requested() {
        let h = Harness::with_paste_sink(Arc::new(RecordingPasteSink::new(
            PasteStatus::CopiedOnly,
            "copiedOnly",
        )));
        let settings = base_settings();

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        h.asr_log.set_finish_text("只复制了");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(h.feedback_code().as_deref(), Some("pasteFallback"));
        assert_eq!(
            state.paste.map(|paste| paste.status),
            Some(PasteStatus::CopiedOnly)
        );
        assert_eq!(
            state.result.map(|result| result.text),
            Some("只复制了".to_string())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn history_retention_never_keeps_no_recording_and_no_record() {
        let h = Harness::new();
        let mut settings = base_settings();
        settings.history_retention = HistoryRetention::Never;

        h.record_frames(&settings, Mode::Dictate, &[1]).await;
        assert_eq!(
            h.audio.recording_path(),
            None,
            "no recording file is requested"
        );
        h.asr_log.set_finish_text("不保存");
        h.coordinator.stop().expect("stop");
        h.wait_idle(Duration::from_secs(10)).await;

        let state = h.state();
        assert_eq!(state.phase, DictationPhase::Done);
        assert_eq!(
            state.result.map(|result| result.text),
            Some("不保存".to_string())
        );
        assert!(h.history_items().is_empty());
        assert!(read_dir_is_empty(&h.paths.audio_dir));
    }

    fn read_dir_is_empty(dir: &Path) -> bool {
        std::fs::read_dir(dir)
            .map(|entries| entries.count() == 0)
            .unwrap_or(true)
    }

    #[tokio::test(start_paused = true)]
    async fn toggle_starts_and_then_stops_a_session() {
        let h = Harness::new();
        let settings = base_settings();

        h.coordinator
            .toggle(&settings, start_request(Mode::Dictate))
            .expect("first toggle");
        h.wait_recording().await;
        assert!(h.coordinator.is_busy());

        h.coordinator
            .toggle(&settings, start_request(Mode::Dictate))
            .expect("second toggle");
        h.wait_idle(Duration::from_secs(15)).await;
        assert_eq!(h.state().phase, DictationPhase::Done);
        assert!(!h.coordinator.is_busy());

        // From a finished session the same key starts the next one.
        h.coordinator
            .toggle(&settings, start_request(Mode::Dictate))
            .expect("third toggle");
        h.wait_recording().await;
        assert_eq!(h.audio.starts(), 2);
        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn warmup_reuses_audio_capture_on_subsequent_start_and_cancels_cleanly() {
        let h = Harness::new();
        let settings = base_settings();

        // Warm-up opens the audio source silently without starting a session.
        h.coordinator.warmup(&settings, Mode::Dictate);
        assert!(
            eventually(Duration::from_secs(1), || h.audio.starts() == 1).await,
            "warm-up should start audio capture"
        );
        assert!(!h.coordinator.is_busy());

        // Starting dictation promotes the warmed-up source instead of opening a second one.
        h.coordinator
            .start(&settings, start_request(Mode::Dictate))
            .expect("start after warmup");
        h.wait_recording().await;
        assert_eq!(h.audio.starts(), 1);
        h.coordinator.cancel().expect("cancel");
        h.wait_idle(Duration::from_secs(5)).await;

        // Warm-up followed by cancel_warmup stops the capture without starting a session.
        h.coordinator.warmup(&settings, Mode::Dictate);
        assert!(
            eventually(Duration::from_secs(1), || h.audio.starts() == 2).await,
            "second warm-up should start audio capture"
        );
        h.coordinator.cancel_warmup();
        assert!(!h.coordinator.is_busy());
    }
}

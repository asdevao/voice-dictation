use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::audio::MicTestController;
use crate::db::Database;
use crate::dictation::DictationCoordinator;
use crate::learning;
use crate::logging::LogStore;
use crate::paths::AppPaths;
use crate::platform::{AudioMuter, PasteSink};
use crate::types::{ConnectionDiagnostics, DictationState, HotkeyConfig, Settings};
use crate::win32::hotkey::{HotkeyManager, InputObserver};

/// Global managed state shared across Tauri commands, tray actions, and future
/// Stage 3/4 subsystems (audio capture, global hotkey hook, ASR/LLM pipeline).
pub struct AppState {
    pub paths: AppPaths,
    pub db: Database,
    /// Persisted settings stored in SQLite (before environment-variable fallbacks).
    pub stored_settings: RwLock<Settings>,
    /// Effective runtime settings (persisted settings with `VOICEDICTATION_*` env fallbacks).
    pub settings: RwLock<Settings>,
    /// Current dictation state; the same cell is updated by `dictation`.
    pub dictation_state: Arc<RwLock<DictationState>>,
    /// Connection diagnostics; the same cell is updated by `dictation`.
    pub diagnostics: Arc<RwLock<ConnectionDiagnostics>>,
    /// Owns the single dictation session slot and the capture/ASR/LLM pipeline.
    pub dictation: DictationCoordinator,
    /// Runs at most one microphone test at a time.
    pub mic_test: Arc<MicTestController>,
    pub hotkey_capturing: AtomicBool,
    pub onboarding_active: AtomicBool,
    /// Global Win32 low-level input hook manager (installed in app setup).
    pub hotkeys: RwLock<Option<Arc<HotkeyManager>>>,
    /// Last logical frame (width, height) reported by the recorder frontend.
    pub recorder_frame: Mutex<Option<(f64, f64)>>,
    /// Learning thread (typing hint, automatic hot words), installed in app
    /// setup.
    pub learning: RwLock<Option<Arc<learning::LearningHandle>>>,
    pub logs: LogStore,
}

impl AppState {
    pub fn new(
        paths: AppPaths,
        db: Database,
        persisted_settings: Settings,
        logs: LogStore,
    ) -> Self {
        let mut effective = persisted_settings.clone();
        effective.apply_env_fallbacks();
        let dictation_state = Arc::new(RwLock::new(DictationState::idle()));
        let diagnostics = Arc::new(RwLock::new(ConnectionDiagnostics::default()));
        let mic_test = Arc::new(MicTestController::new());
        let dictation = DictationCoordinator::new(
            paths.clone(),
            db.clone(),
            Arc::clone(&mic_test),
            Arc::clone(&dictation_state),
            Arc::clone(&diagnostics),
        );
        Self {
            paths,
            db,
            stored_settings: RwLock::new(persisted_settings),
            settings: RwLock::new(effective),
            dictation_state,
            diagnostics,
            dictation,
            mic_test,
            hotkey_capturing: AtomicBool::new(false),
            onboarding_active: AtomicBool::new(false),
            hotkeys: RwLock::new(None),
            recorder_frame: Mutex::new(None),
            learning: RwLock::new(None),
            logs,
        }
    }

    /// Remembers the last logical frame (width, height) reported by the
    /// recorder frontend so the window can be re-placed without a new report.
    pub fn set_recorder_frame(&self, frame: (f64, f64)) {
        match self.recorder_frame.lock() {
            Ok(mut guard) => *guard = Some(frame),
            Err(poisoned) => *poisoned.into_inner() = Some(frame),
        }
    }

    pub fn recorder_frame(&self) -> Option<(f64, f64)> {
        match self.recorder_frame.lock() {
            Ok(guard) => *guard,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// Returns effective runtime settings (persisted values + env fallbacks for empty fields).
    pub fn settings_snapshot(&self) -> Settings {
        self.settings
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Returns raw persisted settings without environment-variable fallbacks.
    pub fn stored_settings_snapshot(&self) -> Settings {
        self.stored_settings
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Updates both persisted and effective runtime settings caches, returning the
    /// effective runtime snapshot.
    pub fn commit_settings(&self, stored: Settings) -> Settings {
        let mut effective = stored.clone();
        effective.apply_env_fallbacks();

        if let Ok(mut guard) = self.stored_settings.write() {
            *guard = stored;
        }
        if let Ok(mut guard) = self.settings.write() {
            *guard = effective.clone();
        }
        effective
    }

    pub fn dictation_snapshot(&self) -> DictationState {
        self.dictation_state
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn diagnostics_snapshot(&self) -> ConnectionDiagnostics {
        self.diagnostics
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Installs the paste/insertion backend (Rust Lane R2 provides the Win32
    /// implementation; the default reports `notSupportedYet`).
    pub fn set_paste_sink(&self, sink: Arc<dyn PasteSink>) {
        self.dictation.set_paste_sink(sink);
    }

    /// Installs the audio muting backend (Rust Lane R2 provides the Win32
    /// implementation; the default does nothing).
    pub fn set_audio_muter(&self, muter: Arc<dyn AudioMuter>) {
        self.dictation.set_audio_muter(muter);
    }

    pub fn is_hotkey_capturing(&self) -> bool {
        self.hotkey_capturing.load(Ordering::SeqCst)
    }

    pub fn set_hotkey_capturing(&self, active: bool) {
        self.hotkey_capturing.store(active, Ordering::SeqCst);
        self.reset_hotkey_state();
    }

    pub fn is_onboarding_active(&self) -> bool {
        self.onboarding_active.load(Ordering::SeqCst)
    }

    pub fn set_onboarding_active(&self, active: bool) {
        self.onboarding_active.store(active, Ordering::SeqCst);
        self.reset_hotkey_state();
    }

    /// Stores the live Win32 hotkey manager installed during app setup.
    pub fn set_hotkey_manager(&self, manager: Arc<HotkeyManager>) {
        match self.hotkeys.write() {
            Ok(mut guard) => *guard = Some(manager),
            Err(poisoned) => *poisoned.into_inner() = Some(manager),
        }
    }

    /// Reloads active global hotkey bindings after settings change.
    pub fn reload_hotkeys(&self, config: &HotkeyConfig) {
        if let Some(manager) = self.hotkey_manager() {
            manager.reload_bindings(config.clone());
        }
    }

    /// Clears transient chord state in the hotkey worker.
    pub fn reset_hotkey_state(&self) {
        if let Some(manager) = self.hotkey_manager() {
            manager.reset_state();
        }
    }

    /// Registers a secondary observer for global input activity (seam for
    /// future R42 typing hint and R43 post-paste edit detection).
    pub fn add_input_observer(&self, observer: Arc<dyn InputObserver>) {
        if let Some(manager) = self.hotkey_manager() {
            manager.add_observer(observer);
        }
    }

    /// Stores the learning thread started in app setup.
    pub fn set_learning(&self, handle: Arc<learning::LearningHandle>) {
        match self.learning.write() {
            Ok(mut guard) => *guard = Some(handle),
            Err(poisoned) => *poisoned.into_inner() = Some(handle),
        }
    }

    /// The learning thread, when it is running.
    pub fn learning(&self) -> Option<Arc<learning::LearningHandle>> {
        match self.learning.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Shuts down the global input hooks cleanly on application exit.
    pub fn shutdown_hotkeys(&self) {
        let manager = match self.hotkeys.write() {
            Ok(mut guard) => guard.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(manager) = manager {
            manager.shutdown();
        }
    }

    fn hotkey_manager(&self) -> Option<Arc<HotkeyManager>> {
        match self.hotkeys.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

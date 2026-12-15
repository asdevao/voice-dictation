//! Windows per-session audio muting via WASAPI (`IAudioSessionManager2` + `ISimpleAudioVolume`).
//!
//! Responsibilities:
//! - Enumerate render audio sessions on the default multimedia output endpoint inside
//!   a dedicated COM MTA worker thread (never on the UI thread).
//! - Mute every non-expired session that is not our own process and is not already muted
//!   by the user (including system sounds so notification chimes do not bleed into the
//!   microphone).
//! - Persist the target session list to `data/muted_sessions.json` *before* muting so
//!   an unclean crash can still restore muted sessions on next launch.
//! - Restore only the sessions we muted, keeping any failed restorations recorded so
//!   the caller can surface `muteRestoreFailed` and a later retry/restart can recover.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, S_OK};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use crate::platform::AudioMuter;

const PERSISTED_VERSION: u32 = 1;

/// Snapshot of a single Windows audio session returned by the session backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSessionInfo {
    pub instance_id: String,
    pub process_id: u32,
    pub is_system_sounds: bool,
    pub is_expired: bool,
    pub is_muted: bool,
}

/// Persisted record of a session that this application muted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PersistedMutedSession {
    pub instance_id: String,
    pub process_id: u32,
    pub is_system_sounds: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct MutedSessionsFile {
    version: u32,
    owner_pid: u32,
    saved_at_ms: i64,
    sessions: Vec<PersistedMutedSession>,
}

/// Low-level audio session operations, isolated behind a trait so bookkeeping,
/// persistence, partial failure handling, and crash recovery can be unit-tested
/// without touching real Windows audio endpoints.
pub trait AudioSessionBackend: Send + Sync {
    /// Lists all sessions currently registered on the default render endpoint.
    fn list_sessions(&self) -> Result<Vec<AudioSessionInfo>, String>;

    /// Applies `muted` to every session matching `targets` that still exists on the
    /// endpoint. Returns `(instance_id, error_message)` pairs for sessions that still
    /// existed and failed to update. Sessions that have already disappeared are treated
    /// as already gone rather than failures.
    fn apply_mute(
        &self,
        targets: &[PersistedMutedSession],
        muted: bool,
    ) -> Result<Vec<(String, String)>, String>;
}

/// Selects the sessions that should be muted when dictation starts.
pub fn select_sessions_to_mute(
    sessions: &[AudioSessionInfo],
    self_pid: u32,
) -> Vec<PersistedMutedSession> {
    let mut seen = HashSet::new();
    let mut selected = Vec::new();
    for session in sessions {
        if session.is_expired || session.is_muted {
            continue;
        }
        // Never mute our own audio cues (interaction sounds).
        if !session.is_system_sounds && session.process_id == self_pid {
            continue;
        }
        if session.instance_id.is_empty() && !session.is_system_sounds {
            continue;
        }
        if seen.insert(session.instance_id.clone()) {
            selected.push(PersistedMutedSession {
                instance_id: session.instance_id.clone(),
                process_id: session.process_id,
                is_system_sounds: session.is_system_sounds,
            });
        }
    }
    selected
}

/// Pure controller coordinating session selection, crash-safe persistence, and restoration.
pub struct AudioMuteController<B: AudioSessionBackend> {
    self_pid: u32,
    state_path: PathBuf,
    backend: B,
    tracked: Mutex<Vec<PersistedMutedSession>>,
}

impl<B: AudioSessionBackend> AudioMuteController<B> {
    pub fn new(self_pid: u32, state_path: PathBuf, backend: B) -> Self {
        Self {
            self_pid,
            state_path,
            backend,
            tracked: Mutex::new(Vec::new()),
        }
    }

    pub fn state_path(&self) -> &Path {
        &self.state_path
    }

    /// Reads any leftover `muted_sessions.json` from an unclean previous exit and
    /// restores those sessions. Returns the number of persisted sessions that were
    /// cleared/restored.
    pub fn recover_persisted(&self) -> Result<usize, String> {
        let persisted = load_persisted_sessions(&self.state_path)?;
        if persisted.is_empty() {
            clear_persisted_sessions(&self.state_path);
            return Ok(0);
        }
        let total = persisted.len();
        let failures = self.backend.apply_mute(&persisted, false)?;
        if failures.is_empty() {
            clear_persisted_sessions(&self.state_path);
            Ok(total)
        } else {
            let failed_ids: HashSet<&str> = failures.iter().map(|(id, _)| id.as_str()).collect();
            let remaining: Vec<PersistedMutedSession> = persisted
                .into_iter()
                .filter(|s| failed_ids.contains(s.instance_id.as_str()))
                .collect();
            let _ = save_persisted_sessions(&self.state_path, self.self_pid, &remaining);
            Err(format_failures(
                "Failed to recover muted audio sessions",
                &failures,
            ))
        }
    }

    /// Mutes all eligible other audio sessions, persisting the candidate list first.
    pub fn mute_others(&self) -> Result<(), String> {
        let sessions = self.backend.list_sessions()?;
        let candidates = select_sessions_to_mute(&sessions, self.self_pid);
        if candidates.is_empty() {
            return Ok(());
        }

        // Merge with any already-tracked sessions (e.g. if a prior restore partially failed)
        // and persist BEFORE muting so an abrupt crash leaves a complete recovery record.
        let mut guard = self.tracked.lock().unwrap_or_else(|e| e.into_inner());
        let mut merged = guard.clone();
        for item in &candidates {
            if !merged
                .iter()
                .any(|existing| existing.instance_id == item.instance_id)
            {
                merged.push(item.clone());
            }
        }
        save_persisted_sessions(&self.state_path, self.self_pid, &merged)?;

        let apply_result = self.backend.apply_mute(&candidates, true);
        match apply_result {
            Ok(failures) => {
                if failures.is_empty() {
                    *guard = merged;
                    Ok(())
                } else {
                    let failed_ids: HashSet<&str> =
                        failures.iter().map(|(id, _)| id.as_str()).collect();
                    let succeeded_ids: HashSet<&str> = candidates
                        .iter()
                        .map(|c| c.instance_id.as_str())
                        .filter(|id| !failed_ids.contains(id))
                        .collect();
                    let kept: Vec<PersistedMutedSession> = merged
                        .into_iter()
                        .filter(|item| {
                            !failed_ids.contains(item.instance_id.as_str())
                                || guard.iter().any(|old| old.instance_id == item.instance_id)
                        })
                        .collect();
                    *guard = kept.clone();
                    if kept.is_empty() {
                        clear_persisted_sessions(&self.state_path);
                    } else {
                        let _ = save_persisted_sessions(&self.state_path, self.self_pid, &kept);
                    }
                    if succeeded_ids.is_empty() {
                        Err(format_failures(
                            "Failed to mute other audio sessions",
                            &failures,
                        ))
                    } else {
                        tracing::warn!(
                            failed = failures.len(),
                            succeeded = succeeded_ids.len(),
                            "Some audio sessions could not be muted"
                        );
                        Ok(())
                    }
                }
            }
            Err(err) => {
                // Backend call failed wholesale; revert persisted file back to prior tracked state.
                if guard.is_empty() {
                    clear_persisted_sessions(&self.state_path);
                } else {
                    let _ = save_persisted_sessions(&self.state_path, self.self_pid, &guard);
                }
                Err(err)
            }
        }
    }

    /// Restores every session muted by this controller (plus any persisted sessions on disk).
    pub fn restore_all(&self) -> Result<(), String> {
        let mut guard = self.tracked.lock().unwrap_or_else(|e| e.into_inner());
        let mut to_restore = guard.clone();
        if let Ok(persisted) = load_persisted_sessions(&self.state_path) {
            for item in persisted {
                if !to_restore
                    .iter()
                    .any(|existing| existing.instance_id == item.instance_id)
                {
                    to_restore.push(item);
                }
            }
        }

        if to_restore.is_empty() {
            clear_persisted_sessions(&self.state_path);
            return Ok(());
        }

        match self.backend.apply_mute(&to_restore, false) {
            Ok(failures) if failures.is_empty() => {
                guard.clear();
                clear_persisted_sessions(&self.state_path);
                Ok(())
            }
            Ok(failures) => {
                let failed_ids: HashSet<&str> =
                    failures.iter().map(|(id, _)| id.as_str()).collect();
                let remaining: Vec<PersistedMutedSession> = to_restore
                    .into_iter()
                    .filter(|s| failed_ids.contains(s.instance_id.as_str()))
                    .collect();
                *guard = remaining.clone();
                let _ = save_persisted_sessions(&self.state_path, self.self_pid, &remaining);
                Err(format_failures(
                    "Failed to restore muted audio sessions",
                    &failures,
                ))
            }
            Err(err) => {
                // Keep all sessions tracked and persisted so a subsequent retry or launch can recover.
                *guard = to_restore.clone();
                let _ = save_persisted_sessions(&self.state_path, self.self_pid, &to_restore);
                Err(err)
            }
        }
    }

    pub fn tracked_sessions(&self) -> Vec<PersistedMutedSession> {
        self.tracked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

fn format_failures(prefix: &str, failures: &[(String, String)]) -> String {
    let details: Vec<String> = failures
        .iter()
        .map(|(id, err)| format!("{id}: {err}"))
        .collect();
    format!("{prefix}: {}", details.join("; "))
}

fn save_persisted_sessions(
    path: &Path,
    owner_pid: u32,
    sessions: &[PersistedMutedSession],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create muted-session directory: {e}"))?;
    }
    let payload = MutedSessionsFile {
        version: PERSISTED_VERSION,
        owner_pid,
        saved_at_ms: Utc::now().timestamp_millis(),
        sessions: sessions.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("Failed to serialize muted sessions: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, &bytes)
        .map_err(|e| format!("Failed to write temporary muted-session file: {e}"))?;
    if fs::rename(&tmp_path, path).is_err() {
        // On Windows, `rename` fails if destination already exists; fall back to direct write.
        fs::write(path, &bytes).map_err(|e| format!("Failed to write muted-session file: {e}"))?;
        let _ = fs::remove_file(&tmp_path);
    }
    Ok(())
}

fn load_persisted_sessions(path: &Path) -> Result<Vec<PersistedMutedSession>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read persisted muted-session file: {e}"))?;
    if content.trim().is_empty() {
        return Ok(Vec::new());
    }
    let parsed: MutedSessionsFile = serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse persisted muted-session file: {e}"))?;
    Ok(parsed.sessions)
}

fn clear_persisted_sessions(path: &Path) {
    if path.exists() && fs::remove_file(path).is_err() {
        // Fallback if file is temporarily locked: overwrite with an empty session list.
        let _ = save_persisted_sessions(path, std::process::id(), &[]);
    }
}

/* -------------------------------------------------------------------------- */
/* Win32 WASAPI COM MTA backend                                               */
/* -------------------------------------------------------------------------- */

enum AudioWorkerCmd {
    List {
        reply: Sender<Result<Vec<AudioSessionInfo>, String>>,
    },
    ApplyMute {
        targets: Vec<PersistedMutedSession>,
        muted: bool,
        reply: Sender<Result<Vec<(String, String)>, String>>,
    },
    Shutdown,
}

struct Win32AudioSessionBackend {
    worker: Mutex<Option<Sender<AudioWorkerCmd>>>,
}

/// Longest wait for one audio session operation. The Windows audio service
/// answers in milliseconds when it is healthy; the bound keeps a hung service
/// from freezing session start, app startup or exit.
const AUDIO_WORKER_TIMEOUT: Duration = Duration::from_secs(8);

impl Win32AudioSessionBackend {
    fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }

    fn ensure_worker(&self) -> Result<Sender<AudioWorkerCmd>, String> {
        let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            return Ok(tx.clone());
        }
        let (tx, rx) = mpsc::channel::<AudioWorkerCmd>();
        thread::Builder::new()
            .name("vd-audio-muter".to_string())
            .spawn(move || audio_muter_worker_loop(rx))
            .map_err(|e| format!("Failed to spawn audio muter thread: {e}"))?;
        *guard = Some(tx.clone());
        Ok(tx)
    }

    fn send_and_wait<T, F>(&self, build: F) -> Result<T, String>
    where
        F: FnOnce(Sender<Result<T, String>>) -> AudioWorkerCmd,
    {
        let tx = self.ensure_worker()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx.send(build(reply_tx)).is_err() {
            // Worker died; clear handle so next call can recreate it.
            let mut guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
            *guard = None;
            return Err("Audio muter worker thread is unavailable".to_string());
        }
        match reply_rx.recv_timeout(AUDIO_WORKER_TIMEOUT) {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(format!(
                "Audio session service did not answer within {} ms",
                AUDIO_WORKER_TIMEOUT.as_millis()
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("Audio muter worker dropped reply channel".to_string())
            }
        }
    }
}

impl Drop for Win32AudioSessionBackend {
    fn drop(&mut self) {
        let guard = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(AudioWorkerCmd::Shutdown);
        }
    }
}

impl AudioSessionBackend for Win32AudioSessionBackend {
    fn list_sessions(&self) -> Result<Vec<AudioSessionInfo>, String> {
        self.send_and_wait(|reply| AudioWorkerCmd::List { reply })
    }

    fn apply_mute(
        &self,
        targets: &[PersistedMutedSession],
        muted: bool,
    ) -> Result<Vec<(String, String)>, String> {
        let targets = targets.to_vec();
        self.send_and_wait(|reply| AudioWorkerCmd::ApplyMute {
            targets,
            muted,
            reply,
        })
    }
}

fn audio_muter_worker_loop(rx: Receiver<AudioWorkerCmd>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    while let Ok(cmd) = rx.recv() {
        match cmd {
            AudioWorkerCmd::List { reply } => {
                let res = unsafe { win32_list_sessions() };
                let _ = reply.send(res);
            }
            AudioWorkerCmd::ApplyMute {
                targets,
                muted,
                reply,
            } => {
                let res = unsafe { win32_apply_mute(&targets, muted) };
                let _ = reply.send(res);
            }
            AudioWorkerCmd::Shutdown => break,
        }
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

unsafe fn open_default_render_session_manager() -> Result<Option<IAudioSessionManager2>, String> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(MMDeviceEnumerator) failed: {e}"))?;

    let device = match enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
        Ok(device) => device,
        Err(err) if err.code() == ERROR_NOT_FOUND.to_hresult() => {
            // No default output device present (e.g., headless system).
            return Ok(None);
        }
        Err(err) => {
            return Err(format!("GetDefaultAudioEndpoint(eRender) failed: {err}"));
        }
    };

    let manager: IAudioSessionManager2 = device
        .Activate(CLSCTX_ALL, None)
        .map_err(|e| format!("IMMDevice::Activate(IAudioSessionManager2) failed: {e}"))?;
    Ok(Some(manager))
}

unsafe fn pwstr_to_string_and_free(raw: PWSTR) -> String {
    if raw.is_null() {
        return String::new();
    }
    let text = raw.to_string().unwrap_or_default();
    CoTaskMemFree(Some(raw.0 as *const core::ffi::c_void));
    text
}

unsafe fn win32_list_sessions() -> Result<Vec<AudioSessionInfo>, String> {
    let Some(manager) = open_default_render_session_manager()? else {
        return Ok(Vec::new());
    };
    let enumerator = manager
        .GetSessionEnumerator()
        .map_err(|e| format!("GetSessionEnumerator failed: {e}"))?;
    let count = enumerator
        .GetCount()
        .map_err(|e| format!("IAudioSessionEnumerator::GetCount failed: {e}"))?;

    let mut sessions = Vec::with_capacity(count.max(0) as usize);
    for idx in 0..count {
        let Ok(ctrl) = enumerator.GetSession(idx) else {
            continue;
        };
        let state = match ctrl.GetState() {
            Ok(s) => s,
            Err(_) => continue,
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
            continue;
        };
        let process_id = ctrl2.GetProcessId().unwrap_or(0);
        let is_system_sounds = ctrl2.IsSystemSoundsSession() == S_OK;
        let instance_id = ctrl2
            .GetSessionInstanceIdentifier()
            .map(|raw| pwstr_to_string_and_free(raw))
            .unwrap_or_default();
        let is_muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);

        sessions.push(AudioSessionInfo {
            instance_id,
            process_id,
            is_system_sounds,
            is_expired: state == AudioSessionStateExpired,
            is_muted,
        });
    }
    Ok(sessions)
}

unsafe fn win32_apply_mute(
    targets: &[PersistedMutedSession],
    muted: bool,
) -> Result<Vec<(String, String)>, String> {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let Some(manager) = open_default_render_session_manager()? else {
        if muted {
            return Ok(Vec::new());
        }
        // Restoring when no default render device exists cannot guarantee audio is unmuted.
        return Err(
            "No default render audio device available while restoring mute state".to_string(),
        );
    };

    let enumerator = manager
        .GetSessionEnumerator()
        .map_err(|e| format!("GetSessionEnumerator failed: {e}"))?;
    let count = enumerator
        .GetCount()
        .map_err(|e| format!("IAudioSessionEnumerator::GetCount failed: {e}"))?;

    let mut failures = Vec::new();
    for idx in 0..count {
        let Ok(ctrl) = enumerator.GetSession(idx) else {
            continue;
        };
        if matches!(ctrl.GetState(), Ok(s) if s == AudioSessionStateExpired) {
            continue;
        }
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let is_system_sounds = ctrl2.IsSystemSoundsSession() == S_OK;
        let instance_id = ctrl2
            .GetSessionInstanceIdentifier()
            .map(|raw| pwstr_to_string_and_free(raw))
            .unwrap_or_default();

        let matched_target = targets.iter().find(|t| {
            (!t.instance_id.is_empty() && t.instance_id == instance_id)
                || (t.is_system_sounds && is_system_sounds)
        });
        let Some(target) = matched_target else {
            continue;
        };

        match ctrl.cast::<ISimpleAudioVolume>() {
            Ok(vol) => {
                if let Err(err) = vol.SetMute(muted, ptr::null()) {
                    failures.push((
                        target.instance_id.clone(),
                        format!("SetMute({muted}) failed: {err}"),
                    ));
                }
            }
            Err(err) => {
                failures.push((
                    target.instance_id.clone(),
                    format!("QueryInterface(ISimpleAudioVolume) failed: {err}"),
                ));
            }
        }
    }

    Ok(failures)
}

/* -------------------------------------------------------------------------- */
/* Public `Win32AudioMuter` implementing `AudioMuter`                         */
/* -------------------------------------------------------------------------- */

/// Production Windows audio muter wired into `AppState` / `DictationCoordinator`.
pub struct Win32AudioMuter {
    controller: AudioMuteController<Win32AudioSessionBackend>,
}

impl Win32AudioMuter {
    pub fn new(muted_sessions_path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            controller: AudioMuteController::new(
                std::process::id(),
                muted_sessions_path,
                Win32AudioSessionBackend::new(),
            ),
        })
    }

    /// Recovers any audio sessions left muted by a previous crashed instance.
    pub fn recover_on_startup(&self) -> Result<usize, String> {
        self.controller.recover_persisted()
    }
}

impl AudioMuter for Win32AudioMuter {
    fn mute_others(&self) -> Result<(), String> {
        self.controller.mute_others()
    }

    fn restore_all(&self) -> Result<(), String> {
        self.controller.restore_all()
    }
}

/// Best-effort synchronous restoration helper for panic hooks, using a fresh short-lived
/// COM MTA thread so it works even if the panicking thread is STA or the worker is gone.
pub fn emergency_restore_persisted(muted_sessions_path: PathBuf) {
    let handle = thread::Builder::new()
        .name("vd-audio-emergency-restore".to_string())
        .spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            if let Ok(persisted) = load_persisted_sessions(&muted_sessions_path) {
                if !persisted.is_empty() {
                    if let Ok(failures) = unsafe { win32_apply_mute(&persisted, false) } {
                        if failures.is_empty() {
                            clear_persisted_sessions(&muted_sessions_path);
                        }
                    }
                }
            }
            if com_ok {
                unsafe { CoUninitialize() };
            }
        });
    if let Ok(h) = handle {
        let _ = h.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use uuid::Uuid;

    #[derive(Clone)]
    struct MockAudioBackend {
        sessions: Arc<Mutex<Vec<AudioSessionInfo>>>,
        fail_mute_ids: Arc<Mutex<HashSet<String>>>,
        fail_unmute_ids: Arc<Mutex<HashSet<String>>>,
        fail_all_unmute: Arc<Mutex<Option<String>>>,
        calls: Arc<Mutex<Vec<(String, bool)>>>,
        /// Optional hook checked at the moment `apply_mute` is called so tests can
        /// assert persistence happened BEFORE muting.
        state_path_to_check: Option<PathBuf>,
        saw_persisted_before_mute: Arc<Mutex<bool>>,
    }

    impl MockAudioBackend {
        fn new(sessions: Vec<AudioSessionInfo>) -> Self {
            Self {
                sessions: Arc::new(Mutex::new(sessions)),
                fail_mute_ids: Arc::new(Mutex::new(HashSet::new())),
                fail_unmute_ids: Arc::new(Mutex::new(HashSet::new())),
                fail_all_unmute: Arc::new(Mutex::new(None)),
                calls: Arc::new(Mutex::new(Vec::new())),
                state_path_to_check: None,
                saw_persisted_before_mute: Arc::new(Mutex::new(false)),
            }
        }

        fn with_persistence_probe(mut self, path: PathBuf) -> Self {
            self.state_path_to_check = Some(path);
            self
        }

        fn session_mute_map(&self) -> HashMap<String, bool> {
            self.sessions
                .lock()
                .unwrap()
                .iter()
                .map(|s| (s.instance_id.clone(), s.is_muted))
                .collect()
        }
    }

    impl AudioSessionBackend for MockAudioBackend {
        fn list_sessions(&self) -> Result<Vec<AudioSessionInfo>, String> {
            Ok(self.sessions.lock().unwrap().clone())
        }

        fn apply_mute(
            &self,
            targets: &[PersistedMutedSession],
            muted: bool,
        ) -> Result<Vec<(String, String)>, String> {
            if muted {
                if let Some(path) = &self.state_path_to_check {
                    if let Ok(persisted) = load_persisted_sessions(path) {
                        if persisted.len() == targets.len() {
                            *self.saw_persisted_before_mute.lock().unwrap() = true;
                        }
                    }
                }
            } else if let Some(err) = self.fail_all_unmute.lock().unwrap().clone() {
                return Err(err);
            }

            let mut sessions = self.sessions.lock().unwrap();
            let fail_set = if muted {
                self.fail_mute_ids.lock().unwrap().clone()
            } else {
                self.fail_unmute_ids.lock().unwrap().clone()
            };

            let mut failures = Vec::new();
            for session in sessions.iter_mut() {
                if session.is_expired {
                    continue;
                }
                let matched = targets.iter().find(|t| {
                    t.instance_id == session.instance_id
                        || (t.is_system_sounds && session.is_system_sounds)
                });
                let Some(target) = matched else {
                    continue;
                };
                self.calls
                    .lock()
                    .unwrap()
                    .push((target.instance_id.clone(), muted));
                if fail_set.contains(&target.instance_id) {
                    failures.push((
                        target.instance_id.clone(),
                        format!("simulated failure muted={muted}"),
                    ));
                } else {
                    session.is_muted = muted;
                }
            }
            Ok(failures)
        }
    }

    fn temp_state_path(label: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-tmp")
            .join(format!("audio_mute_{label}_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("muted_sessions.json")
    }

    fn sample_sessions() -> Vec<AudioSessionInfo> {
        vec![
            AudioSessionInfo {
                instance_id: "self-app".to_string(),
                process_id: 1000,
                is_system_sounds: false,
                is_expired: false,
                is_muted: false,
            },
            AudioSessionInfo {
                instance_id: "music-player".to_string(),
                process_id: 2000,
                is_system_sounds: false,
                is_expired: false,
                is_muted: false,
            },
            AudioSessionInfo {
                instance_id: "already-muted-browser".to_string(),
                process_id: 3000,
                is_system_sounds: false,
                is_expired: false,
                is_muted: true,
            },
            AudioSessionInfo {
                instance_id: "expired-game".to_string(),
                process_id: 4000,
                is_system_sounds: false,
                is_expired: true,
                is_muted: false,
            },
            AudioSessionInfo {
                instance_id: "sys-sounds".to_string(),
                process_id: 0,
                is_system_sounds: true,
                is_expired: false,
                is_muted: false,
            },
        ]
    }

    #[test]
    fn mute_and_restore_preserves_self_and_pre_muted_sessions_and_persists_before_muting() {
        let path = temp_state_path("basic");
        let backend = MockAudioBackend::new(sample_sessions()).with_persistence_probe(path.clone());
        let controller = AudioMuteController::new(1000, path.clone(), backend.clone());

        controller.mute_others().unwrap();

        // Persistence must have happened BEFORE apply_mute ran.
        assert!(*backend.saw_persisted_before_mute.lock().unwrap());
        assert!(path.exists());

        let states = backend.session_mute_map();
        assert!(!states["self-app"], "own process audio must stay unmuted");
        assert!(states["music-player"], "other playing app must be muted");
        assert!(states["sys-sounds"], "system sounds must be muted");
        assert!(
            states["already-muted-browser"],
            "pre-muted session stays muted"
        );
        assert!(!states["expired-game"], "expired session untouched");

        let persisted = load_persisted_sessions(&path).unwrap();
        assert_eq!(persisted.len(), 2);

        controller.restore_all().unwrap();

        let states = backend.session_mute_map();
        assert!(!states["music-player"], "muted app must be restored");
        assert!(!states["sys-sounds"], "system sounds must be restored");
        assert!(
            states["already-muted-browser"],
            "pre-muted app must NOT be unmuted on restore"
        );
        assert!(
            !path.exists() || load_persisted_sessions(&path).unwrap().is_empty(),
            "persisted state must be cleared after clean restore"
        );
    }

    #[test]
    fn crash_recovery_restores_persisted_sessions_on_next_launch() {
        let path = temp_state_path("crash_recovery");
        let backend = MockAudioBackend::new(sample_sessions());

        // First instance mutes other apps and "crashes" (dropped without restore_all).
        {
            let first_instance = AudioMuteController::new(1000, path.clone(), backend.clone());
            first_instance.mute_others().unwrap();
            assert!(backend.session_mute_map()["music-player"]);
            assert!(backend.session_mute_map()["sys-sounds"]);
            assert!(path.exists());
        }

        // Second instance starts with a new PID and runs startup recovery.
        let second_instance = AudioMuteController::new(9999, path.clone(), backend.clone());
        let recovered = second_instance.recover_persisted().unwrap();
        assert_eq!(recovered, 2);

        let states = backend.session_mute_map();
        assert!(!states["music-player"]);
        assert!(!states["sys-sounds"]);
        assert!(states["already-muted-browser"]);
        assert!(!path.exists() || load_persisted_sessions(&path).unwrap().is_empty());
    }

    #[test]
    fn restore_failure_surfaces_error_and_retains_failed_sessions_for_retry() {
        let path = temp_state_path("restore_fail");
        let backend = MockAudioBackend::new(sample_sessions());
        let controller = AudioMuteController::new(1000, path.clone(), backend.clone());

        controller.mute_others().unwrap();
        backend
            .fail_unmute_ids
            .lock()
            .unwrap()
            .insert("music-player".to_string());

        let err = controller.restore_all().unwrap_err();
        assert!(err.contains("music-player"));

        // sys-sounds succeeded, music-player remained muted and persisted.
        let states = backend.session_mute_map();
        assert!(!states["sys-sounds"]);
        assert!(states["music-player"]);

        let remaining = load_persisted_sessions(&path).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].instance_id, "music-player");

        // Once the transient failure clears, retry restores the remaining session.
        backend.fail_unmute_ids.lock().unwrap().clear();
        controller.restore_all().unwrap();
        assert!(!backend.session_mute_map()["music-player"]);
        assert!(load_persisted_sessions(&path).unwrap().is_empty());
    }

    #[test]
    fn disappeared_session_during_recording_does_not_fail_restore() {
        let path = temp_state_path("disappeared");
        let backend = MockAudioBackend::new(sample_sessions());
        let controller = AudioMuteController::new(1000, path.clone(), backend.clone());

        controller.mute_others().unwrap();

        // Simulate music-player exiting before recording ends.
        backend
            .sessions
            .lock()
            .unwrap()
            .retain(|s| s.instance_id != "music-player");

        controller.restore_all().unwrap();
        assert!(!backend.session_mute_map()["sys-sounds"]);
        assert!(load_persisted_sessions(&path).unwrap().is_empty());
    }

    #[test]
    fn backend_outage_on_restore_keeps_all_persisted_sessions() {
        let path = temp_state_path("outage");
        let backend = MockAudioBackend::new(sample_sessions());
        let controller = AudioMuteController::new(1000, path.clone(), backend.clone());

        controller.mute_others().unwrap();
        *backend.fail_all_unmute.lock().unwrap() = Some("audio service restarted".to_string());

        let err = controller.restore_all().unwrap_err();
        assert!(err.contains("audio service restarted"));
        assert_eq!(load_persisted_sessions(&path).unwrap().len(), 2);
        assert_eq!(controller.tracked_sessions().len(), 2);
    }
}

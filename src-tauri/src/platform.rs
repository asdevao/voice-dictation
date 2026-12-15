//! Platform extension traits (clean seam for the Win32 integration lane).
//!
//! The dictation coordinator and the Tauri commands only depend on the
//! [`PasteSink`] and [`AudioMuter`] traits. Real implementations (clipboard-safe
//! paste, foreground window capture, per-application audio muting) are installed
//! through `AppState::set_paste_sink` / `AppState::set_audio_muter` without
//! touching the state machine.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::types::{PasteResult, PasteStatus, Settings};

/// Paste code used while no platform implementation is installed.
pub const PASTE_CODE_NOT_SUPPORTED_YET: &str = "notSupportedYet";
/// Paste code used when auto paste is switched off in the settings.
pub const PASTE_CODE_NOT_REQUESTED: &str = "notRequested";

/// Editability verdict for the focused control in a captured target window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TargetEditability {
    /// Editability could not be determined; callers allow a paste attempt.
    #[default]
    Unknown,
    /// The focused control accepts text input.
    Editable,
    /// The focused control explicitly does not accept text input.
    NotEditable,
}

/// Foreground target captured when a dictation session starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSnapshot {
    /// Native top-level window handle rendered as a hex string (`None` when unknown).
    pub handle: Option<String>,
    pub app_name: Option<String>,
    pub window_title: Option<String>,
    /// Native focused child window handle (`GUITHREADINFO.hwndFocus`) if known.
    #[serde(default)]
    pub focus_handle: Option<String>,
    /// Editability hint captured at session start.
    #[serde(default)]
    pub editability: TargetEditability,
    /// Whether the target process belongs to the terminal-class process list.
    #[serde(default)]
    pub is_terminal: bool,
    /// Whether the target process is running elevated (administrator).
    #[serde(default)]
    pub is_elevated: bool,
}

/// Result of delivering the final text to the captured target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteOutcome {
    pub result: PasteResult,
    /// Application name that received the text.
    pub app_name: Option<String>,
}

#[async_trait]
pub trait PasteSink: Send + Sync {
    /// Captures the foreground window that should receive the dictated text.
    fn capture_target(&self) -> TargetSnapshot {
        TargetSnapshot::default()
    }

    /// Delivers `text` to `target`, following the paste related `settings`.
    async fn deliver_text(
        &self,
        text: &str,
        target: &TargetSnapshot,
        settings: &Settings,
    ) -> PasteOutcome;
}

/// Placeholder paste sink: reports honestly that no platform paste exists yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopPasteSink;

#[async_trait]
impl PasteSink for NoopPasteSink {
    async fn deliver_text(
        &self,
        _text: &str,
        target: &TargetSnapshot,
        settings: &Settings,
    ) -> PasteOutcome {
        let code = if settings.auto_paste {
            PASTE_CODE_NOT_SUPPORTED_YET
        } else {
            PASTE_CODE_NOT_REQUESTED
        };
        PasteOutcome {
            result: PasteResult {
                status: PasteStatus::NotInserted,
                code: code.to_string(),
            },
            app_name: target.app_name.clone(),
        }
    }
}

pub trait AudioMuter: Send + Sync {
    /// Mutes every other audio session while dictation is running.
    fn mute_others(&self) -> Result<(), String>;
    /// Restores every session muted by `mute_others`.
    fn restore_all(&self) -> Result<(), String>;
}

/// Placeholder muter: does nothing and reports success.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopAudioMuter;

impl AudioMuter for NoopAudioMuter {
    fn mute_others(&self) -> Result<(), String> {
        Ok(())
    }

    fn restore_all(&self) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn noop_sink_never_reports_a_successful_paste() {
        let sink = NoopPasteSink;
        let target = TargetSnapshot {
            app_name: Some("Editor".to_string()),
            ..TargetSnapshot::default()
        };

        let with_auto_paste = sink
            .deliver_text("hello", &target, &Settings::default())
            .await;
        assert_eq!(with_auto_paste.result.status, PasteStatus::NotInserted);
        assert_eq!(with_auto_paste.result.code, PASTE_CODE_NOT_SUPPORTED_YET);
        assert_eq!(with_auto_paste.app_name.as_deref(), Some("Editor"));

        let without_auto_paste = sink
            .deliver_text(
                "hello",
                &target,
                &Settings {
                    auto_paste: false,
                    ..Settings::default()
                },
            )
            .await;
        assert_eq!(without_auto_paste.result.status, PasteStatus::NotInserted);
        assert_eq!(without_auto_paste.result.code, PASTE_CODE_NOT_REQUESTED);
    }

    #[test]
    fn default_target_snapshot_is_unknown() {
        let snapshot = NoopPasteSink.capture_target();
        assert_eq!(snapshot, TargetSnapshot::default());
        assert_eq!(snapshot.handle, None);
    }

    #[test]
    fn noop_muter_succeeds() {
        assert_eq!(NoopAudioMuter.mute_others(), Ok(()));
        assert_eq!(NoopAudioMuter.restore_all(), Ok(()));
    }
}

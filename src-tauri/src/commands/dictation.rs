use tauri::{AppHandle, State};

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::types::{DictationPhase, DictationState, RetryDictationReq, StartDictationReq};
use crate::windows;

#[tauri::command]
pub async fn get_dictation_state(state: State<'_, AppState>) -> AppResult<DictationState> {
    Ok(state.dictation_snapshot())
}

/// Starts a session and returns immediately; progress arrives through
/// `dictation:state`. The effective settings (including the configured
/// microphone) are read from the managed state.
#[tauri::command]
pub async fn start_dictation(state: State<'_, AppState>, req: StartDictationReq) -> AppResult<()> {
    let settings = state.settings_snapshot();
    state.dictation.start(&settings, req)
}

/// Requests a clean stop; the recognized tail is still processed.
#[tauri::command]
pub async fn stop_dictation(state: State<'_, AppState>) -> AppResult<()> {
    state.dictation.stop()
}

/// Discards the running session.
#[tauri::command]
pub async fn cancel_dictation(state: State<'_, AppState>) -> AppResult<()> {
    state.dictation.cancel()
}

/// Re-runs the text processing (or the recognition) of a history record.
#[tauri::command]
pub async fn retry_dictation(state: State<'_, AppState>, req: RetryDictationReq) -> AppResult<()> {
    let settings = state.settings_snapshot();
    state.dictation.retry(&settings, req.history_id)
}

/// Called by the recorder window when the user dismisses the result card or
/// the feedback notice, or when its auto-hide delay elapsed.
#[tauri::command]
pub async fn dismiss_dictation_feedback(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<()> {
    let (terminal, snapshot) = {
        let mut guard = state
            .dictation_state
            .write()
            .map_err(|_| AppError::internal("Dictation state lock poisoned"))?;
        guard.feedback = None;
        guard.result = None;
        guard.paste = None;
        let terminal = matches!(
            guard.phase,
            DictationPhase::Done | DictationPhase::Failed | DictationPhase::Cancelled
        );
        if terminal {
            *guard = DictationState::idle();
        }
        (terminal, guard.clone())
    };

    if terminal {
        windows::hide_recorder_window(&app)?;
    }

    windows::emit_dictation_state(&app, &snapshot);
    Ok(())
}

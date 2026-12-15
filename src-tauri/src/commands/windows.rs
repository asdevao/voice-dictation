use tauri::{AppHandle, State};

use crate::error::{AppError, AppResult};
use crate::settings::validate_language_code;
use crate::state::AppState;
use crate::types::{
    DismissToastNoticeReq, OpenLanguagePickerReq, ResizeRecorderReq, SelectTargetLanguageReq,
    SetRecorderPassthroughReq, UndoHotWordReq,
};
use crate::windows;

#[tauri::command]
pub async fn set_recorder_passthrough(
    app: AppHandle,
    req: SetRecorderPassthroughReq,
) -> AppResult<()> {
    windows::set_recorder_passthrough(&app, req.passthrough)
}

#[tauri::command]
pub async fn resize_recorder(app: AppHandle, req: ResizeRecorderReq) -> AppResult<()> {
    windows::resize_recorder_window(&app, req.width, req.height)
}

#[tauri::command]
pub async fn open_language_picker(app: AppHandle, req: OpenLanguagePickerReq) -> AppResult<()> {
    windows::open_language_picker_window(&app, req.anchor)
}

#[tauri::command]
pub async fn close_language_picker(app: AppHandle) -> AppResult<()> {
    windows::close_language_picker_window(&app)
}

#[tauri::command]
pub async fn select_target_language(
    app: AppHandle,
    state: State<'_, AppState>,
    req: SelectTargetLanguageReq,
) -> AppResult<()> {
    let code = validate_language_code(&req.code)?;

    let mut updated_stored = state.stored_settings_snapshot();
    updated_stored.target_language = code;

    let db = state.db.clone();
    let to_save = updated_stored.clone();
    tokio::task::spawn_blocking(move || db.save_settings(&to_save))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;

    let runtime_settings = state.commit_settings(updated_stored);
    windows::emit_settings_changed(&app, &runtime_settings);
    let _ = windows::close_language_picker_window(&app);
    Ok(())
}

#[tauri::command]
pub async fn dismiss_toast_notice(
    app: AppHandle,
    state: State<'_, AppState>,
    req: DismissToastNoticeReq,
) -> AppResult<()> {
    tracing::debug!(kind = ?req.kind, "Dismissing toast notice window");
    // The learning thread stops counting a closed typing hint and may show
    // the next notice.
    if let Some(learning) = state.learning() {
        learning.dismiss(req.kind);
    }
    windows::hide_toast_notice_window(&app)
}

#[tauri::command]
pub async fn undo_hot_word(state: State<'_, AppState>, req: UndoHotWordReq) -> AppResult<()> {
    let id = req.id.trim().to_string();
    if id.is_empty() {
        return Err(AppError::invalid_arg("Hot word id cannot be empty"));
    }
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.delete_hot_words(&[id]))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;
    Ok(())
}

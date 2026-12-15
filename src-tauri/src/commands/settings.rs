use chrono::Utc;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt as AutostartExt;

use crate::error::{AppError, AppResult};
use crate::settings::validate_and_normalize_hotkeys;
use crate::state::AppState;
use crate::types::{SetHistoryRetentionReq, Settings, UpdateHotkeysReq, UpdateSettingsReq};
use crate::windows;

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> AppResult<Settings> {
    Ok(state.settings_snapshot())
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    req: UpdateSettingsReq,
) -> AppResult<Settings> {
    let previous = state.settings_snapshot();
    let mut updated_stored = state.stored_settings_snapshot();
    updated_stored.apply_patch(&req.patch)?;

    // Register or remove the OS autostart entry first: it is the step that can
    // fail, and the stored flag must not claim an entry that does not exist.
    if previous.launch_at_login != updated_stored.launch_at_login {
        sync_autostart(&app, updated_stored.launch_at_login)?;
    }

    let db = state.db.clone();
    let to_save = updated_stored.clone();
    tokio::task::spawn_blocking(move || db.save_settings(&to_save))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;

    let runtime_settings = state.commit_settings(updated_stored);

    // The broadcast also refreshes the tray (language, hotkey labels, autostart).
    windows::emit_settings_changed(&app, &runtime_settings);
    Ok(runtime_settings)
}

/// Switches start-at-login from the tray menu check item and returns the saved settings.
pub async fn set_launch_at_login<R: tauri::Runtime>(
    app: &AppHandle<R>,
    enabled: bool,
) -> AppResult<Settings> {
    let state = app.state::<AppState>();
    let mut updated_stored = state.stored_settings_snapshot();
    updated_stored.launch_at_login = enabled;

    sync_autostart(app, enabled)?;

    let db = state.db.clone();
    let to_save = updated_stored.clone();
    tokio::task::spawn_blocking(move || db.save_settings(&to_save))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;

    let runtime_settings = state.commit_settings(updated_stored);
    windows::emit_settings_changed(app, &runtime_settings);
    Ok(runtime_settings)
}

#[tauri::command]
pub async fn update_hotkeys(
    app: AppHandle,
    state: State<'_, AppState>,
    req: UpdateHotkeysReq,
) -> AppResult<Settings> {
    let normalized = validate_and_normalize_hotkeys(&req.hotkeys)?;

    let mut updated_stored = state.stored_settings_snapshot();
    updated_stored.hotkeys = normalized;

    let db = state.db.clone();
    let to_save = updated_stored.clone();
    tokio::task::spawn_blocking(move || db.save_settings(&to_save))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;

    let runtime_settings = state.commit_settings(updated_stored);
    state.reload_hotkeys(&runtime_settings.hotkeys);
    windows::emit_settings_changed(&app, &runtime_settings);
    Ok(runtime_settings)
}

#[tauri::command]
pub async fn begin_hotkey_capture(state: State<'_, AppState>) -> AppResult<()> {
    state.set_hotkey_capturing(true);
    tracing::debug!("Entered hotkey capture mode");
    Ok(())
}

#[tauri::command]
pub async fn end_hotkey_capture(state: State<'_, AppState>) -> AppResult<()> {
    state.set_hotkey_capturing(false);
    tracing::debug!("Exited hotkey capture mode");
    Ok(())
}

#[tauri::command]
pub async fn set_history_retention(
    app: AppHandle,
    state: State<'_, AppState>,
    req: SetHistoryRetentionReq,
) -> AppResult<()> {
    let mut updated_stored = state.stored_settings_snapshot();
    updated_stored.history_retention = req.value;

    let db = state.db.clone();
    let paths = state.paths.clone();
    let retention = req.value;
    let to_save = updated_stored.clone();
    let now_ms = Utc::now().timestamp_millis();

    let expired_audio = tokio::task::spawn_blocking(move || -> AppResult<Vec<String>> {
        db.save_settings(&to_save)?;
        db.cleanup_retention(retention, now_ms)
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))??;

    if !expired_audio.is_empty() {
        tokio::task::spawn_blocking(move || paths.remove_audio_files(&expired_audio))
            .await
            .map_err(|err| AppError::internal(format!("Task join error: {err}")))?;
    }

    let runtime_settings = state.commit_settings(updated_stored);
    windows::emit_settings_changed(&app, &runtime_settings);
    Ok(())
}

/// Registers or removes the OS autostart entry. A failure is returned so the
/// caller does not store a start-at-login flag the system does not honour.
pub fn sync_autostart<R: tauri::Runtime>(app: &AppHandle<R>, enabled: bool) -> AppResult<()> {
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    result.map_err(|err| {
        AppError::io(format!(
            "Failed to update the OS autostart registration (enabled = {enabled}): {err}"
        ))
    })
}

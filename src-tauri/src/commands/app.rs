use std::path::Path;

use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};
use crate::shutdown;
use crate::state::AppState;
use crate::types::{
    AppInfo, OpenExternalUrlReq, OpenPathReq, OpenSettingsReq, SetOnboardingActiveReq,
    ShowMainWindowReq,
};
use crate::windows;

#[tauri::command]
pub async fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> AppResult<AppInfo> {
    let pkg = app.package_info();
    Ok(AppInfo {
        name: pkg.name.clone(),
        version: pkg.version.to_string(),
        data_dir: state.paths.root_dir.to_string_lossy().into_owned(),
        log_dir: state.paths.logs_dir.to_string_lossy().into_owned(),
    })
}

#[tauri::command]
pub async fn show_main_window(app: AppHandle, req: ShowMainWindowReq) -> AppResult<()> {
    windows::show_main_window(&app, Some(req.page))
}

#[tauri::command]
pub async fn hide_main_window(app: AppHandle) -> AppResult<()> {
    windows::hide_main_window(&app)
}

#[tauri::command]
pub async fn set_onboarding_active(
    state: State<'_, AppState>,
    req: SetOnboardingActiveReq,
) -> AppResult<()> {
    state.set_onboarding_active(req.active);
    Ok(())
}

#[tauri::command]
pub async fn open_settings(app: AppHandle, req: OpenSettingsReq) -> AppResult<()> {
    windows::open_settings_window(&app, req.tab)
}

#[tauri::command]
pub async fn hide_settings(app: AppHandle) -> AppResult<()> {
    windows::hide_settings_window(&app)
}

#[tauri::command]
pub async fn open_external_url(app: AppHandle, req: OpenExternalUrlReq) -> AppResult<()> {
    let url = req.url.trim();
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(AppError::invalid_arg(
            "Only http:// and https:// external URLs are allowed",
        ));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| AppError::io(format!("Failed to open external URL: {err}")))
}

#[tauri::command]
pub async fn open_path(app: AppHandle, req: OpenPathReq) -> AppResult<()> {
    let trimmed = req.path.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_arg("Path cannot be empty"));
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return Err(AppError::not_found(format!(
            "Path does not exist: {trimmed}"
        )));
    }
    app.opener()
        .open_path(trimmed, None::<&str>)
        .map_err(|err| AppError::io(format!("Failed to open path: {err}")))
}

#[tauri::command]
pub async fn open_windows_microphone_settings(app: AppHandle) -> AppResult<()> {
    app.opener()
        .open_url("ms-settings:privacy-microphone", None::<&str>)
        .map_err(|err| AppError::io(format!("Failed to open Windows microphone settings: {err}")))
}

#[tauri::command]
pub async fn restart_app(app: AppHandle) -> AppResult<()> {
    // The command runs off the main thread, so the restart goes through the
    // exit events, which run the cleanup again; running it here first keeps
    // the exit path explicit (it runs only once).
    shutdown::log_failures(&shutdown::run_all("restart command"));
    app.restart();
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) -> AppResult<()> {
    shutdown::log_failures(&shutdown::run_all("quit command"));
    app.exit(0);
    Ok(())
}

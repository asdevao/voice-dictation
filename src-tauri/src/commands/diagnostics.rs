use chrono::Local;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult};
use crate::i18n::log_export_dialog_title;
use crate::state::AppState;
use crate::types::{ConnectionDiagnostics, ListLogsReq, LogEntry, PathResult, TestResult};

#[tauri::command]
pub async fn list_logs(state: State<'_, AppState>, req: ListLogsReq) -> AppResult<Vec<LogEntry>> {
    Ok(state.logs.list(req.limit))
}

#[tauri::command]
pub async fn clear_log_view(state: State<'_, AppState>) -> AppResult<()> {
    state.logs.clear();
    Ok(())
}

#[tauri::command]
pub async fn open_log_dir(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let log_dir = state.paths.logs_dir.to_string_lossy().into_owned();
    app.opener()
        .open_path(&log_dir, None::<&str>)
        .map_err(|err| AppError::io(format!("Failed to open log directory: {err}")))
}

#[tauri::command]
pub async fn export_logs(app: AppHandle, state: State<'_, AppState>) -> AppResult<PathResult> {
    let lang = state.settings_snapshot().ui_language;
    let title = log_export_dialog_title(lang).to_string();
    let default_name = format!(
        "VoiceDictation-logs-{}.log",
        Local::now().format("%Y%m%d-%H%M%S")
    );
    let logs = state.logs.clone();

    tokio::task::spawn_blocking(move || -> AppResult<PathResult> {
        let selected = app
            .dialog()
            .file()
            .set_title(&title)
            .set_file_name(&default_name)
            .add_filter("Log files", &["log", "txt"])
            .blocking_save_file();

        let Some(file_path) = selected else {
            return Ok(PathResult { path: None });
        };

        let path_buf = file_path.into_path().map_err(|err| {
            AppError::io(format!(
                "Selected export target is not a filesystem path: {err}"
            ))
        })?;
        logs.export_to_path(&path_buf)?;

        Ok(PathResult {
            path: Some(path_buf.to_string_lossy().into_owned()),
        })
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn get_connection_diagnostics(
    state: State<'_, AppState>,
) -> AppResult<ConnectionDiagnostics> {
    Ok(state.diagnostics_snapshot())
}

/// Opens a real streaming ASR session with the saved configuration (TCP,
/// proxy, TLS, WebSocket handshake and one silence frame).
#[tauri::command]
pub async fn test_asr_connection(state: State<'_, AppState>) -> AppResult<TestResult> {
    let config = state.settings_snapshot().asr;
    Ok(crate::asr::dotc::test_asr_connection(&config).await)
}

/// Sends a minimal chat completion with the saved LLM configuration.
#[tauri::command]
pub async fn test_llm_connection(state: State<'_, AppState>) -> AppResult<TestResult> {
    let config = state.settings_snapshot().llm;
    Ok(crate::processor::llm::test_llm_connection(&config).await)
}

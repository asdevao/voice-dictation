use chrono::{Local, TimeZone};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::error::{AppError, AppResult};
use crate::export::generate_history_docx;
use crate::i18n::{history_export_dialog_title, save_audio_dialog_title};
use crate::state::AppState;
use crate::types::{
    ClearHistoryReq, DeleteHistoryReq, ExportHistoryDocxReq, GetHistoryReq, HistoryDetail,
    HistoryItem, ListHistoryReq, Page, PathResult, SaveHistoryAudioReq,
};

#[tauri::command]
pub async fn list_history(
    state: State<'_, AppState>,
    req: ListHistoryReq,
) -> AppResult<Page<HistoryItem>> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.list_history(&req))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn get_history(
    state: State<'_, AppState>,
    req: GetHistoryReq,
) -> AppResult<HistoryDetail> {
    let db = state.db.clone();
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || {
        let mut detail = db.get_history(&req.id)?;
        if let Some(rel) = detail.audio_path.as_deref() {
            if let Some(resolved) = paths.resolve_audio_path(rel) {
                detail.audio_path = Some(resolved.to_string_lossy().into_owned());
            }
        }
        Ok(detail)
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn delete_history(state: State<'_, AppState>, req: DeleteHistoryReq) -> AppResult<()> {
    let db = state.db.clone();
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let audio_paths = db.delete_history(&req.ids)?;
        paths.remove_audio_files(&audio_paths);
        Ok(())
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn clear_history(state: State<'_, AppState>, req: ClearHistoryReq) -> AppResult<()> {
    let db = state.db.clone();
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || -> AppResult<()> {
        let audio_paths = db.clear_history(req.mode)?;
        paths.remove_audio_files(&audio_paths);
        Ok(())
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

/// Exported records keep the order of `ids`; the document lists them from
/// oldest to newest. Returns `path = None` when the user cancels the dialog.
#[tauri::command]
pub async fn export_history_docx(
    app: AppHandle,
    state: State<'_, AppState>,
    req: ExportHistoryDocxReq,
) -> AppResult<PathResult> {
    if req.ids.is_empty() {
        return Err(AppError::invalid_arg(
            "Select at least one history record to export",
        ));
    }
    let lang = state.settings_snapshot().ui_language;
    let title = history_export_dialog_title(lang).to_string();
    let default_name = format!(
        "VoiceDictation-history-{}.docx",
        Local::now().format("%Y%m%d-%H%M%S")
    );
    let db = state.db.clone();

    tokio::task::spawn_blocking(move || -> AppResult<PathResult> {
        let selected = app
            .dialog()
            .file()
            .set_title(&title)
            .set_file_name(&default_name)
            .add_filter("Word document", &["docx"])
            .blocking_save_file();

        let Some(file_path) = selected else {
            return Ok(PathResult { path: None });
        };
        let mut path_buf = file_path.into_path().map_err(|err| {
            AppError::io(format!(
                "Selected export target is not a filesystem path: {err}"
            ))
        })?;
        let is_docx = path_buf
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("docx"));
        if !is_docx {
            let mut name = path_buf.file_name().unwrap_or_default().to_os_string();
            name.push(".docx");
            path_buf.set_file_name(name);
        }

        let items = db.get_history_items(&req.ids)?;
        generate_history_docx(&items, lang, &path_buf)?;

        Ok(PathResult {
            path: Some(path_buf.to_string_lossy().into_owned()),
        })
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

/// Copies the recording of a history record to a user-chosen location. The
/// record and its audio file are verified before the dialog opens.
#[tauri::command]
pub async fn save_history_audio(
    app: AppHandle,
    state: State<'_, AppState>,
    req: SaveHistoryAudioReq,
) -> AppResult<PathResult> {
    let lang = state.settings_snapshot().ui_language;
    let title = save_audio_dialog_title(lang).to_string();
    let db = state.db.clone();
    let paths = state.paths.clone();

    tokio::task::spawn_blocking(move || -> AppResult<PathResult> {
        let detail = db.get_history(&req.id)?;
        let Some(relative) = detail.audio_path.as_deref() else {
            return Err(AppError::new(
                "audioNotAvailable",
                "This record has no saved recording",
            ));
        };
        let source = paths.resolve_audio_path(relative).ok_or_else(|| {
            AppError::new("audioNotAvailable", "This record has no saved recording")
        })?;
        if !source.is_file() {
            return Err(AppError::new(
                "audioNotAvailable",
                "The recording file of this record no longer exists",
            ));
        }

        let stamp = Local
            .timestamp_millis_opt(detail.item.created_at)
            .single()
            .map(|time| time.format("%Y%m%d-%H%M%S").to_string())
            .unwrap_or_else(|| detail.item.id.clone());
        let default_name = format!("VoiceDictation-{stamp}.wav");
        let selected = app
            .dialog()
            .file()
            .set_title(&title)
            .set_file_name(&default_name)
            .add_filter("WAV audio", &["wav"])
            .blocking_save_file();

        let Some(file_path) = selected else {
            return Ok(PathResult { path: None });
        };
        let mut path_buf = file_path.into_path().map_err(|err| {
            AppError::io(format!(
                "Selected save target is not a filesystem path: {err}"
            ))
        })?;
        let is_wav = path_buf
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"));
        if !is_wav {
            let mut name = path_buf.file_name().unwrap_or_default().to_os_string();
            name.push(".wav");
            path_buf.set_file_name(name);
        }
        let same_file = match (source.canonicalize(), path_buf.canonicalize()) {
            (Ok(left), Ok(right)) => left == right,
            _ => path_buf == source,
        };
        if same_file {
            return Err(AppError::invalid_arg(
                "Choose a different location than the stored recording",
            ));
        }

        std::fs::copy(&source, &path_buf)
            .map_err(|err| AppError::io(format!("Failed to copy the recording: {err}")))?;

        Ok(PathResult {
            path: Some(path_buf.to_string_lossy().into_owned()),
        })
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

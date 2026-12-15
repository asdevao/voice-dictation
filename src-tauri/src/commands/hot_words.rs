use std::fs;
use std::path::Path;

use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::types::{
    AddHotWordsReq, DeleteHotWordsReq, HotWord, HotWordImportResult, HotWordSource,
    ImportHotWordsFileReq, ListHotWordsReq, Page, UpdateHotWordReq,
};

const MAX_IMPORT_FILE_BYTES: u64 = 1024 * 1024; // 1 MB (per R29)

#[tauri::command]
pub async fn list_hot_words(
    state: State<'_, AppState>,
    req: ListHotWordsReq,
) -> AppResult<Page<HotWord>> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.list_hot_words(&req))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn add_hot_words(
    state: State<'_, AppState>,
    req: AddHotWordsReq,
) -> AppResult<HotWordImportResult> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.add_hot_words(&req.words, HotWordSource::Manual))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn update_hot_word(
    state: State<'_, AppState>,
    req: UpdateHotWordReq,
) -> AppResult<HotWord> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.update_hot_word(&req.id, &req.word))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn delete_hot_words(state: State<'_, AppState>, req: DeleteHotWordsReq) -> AppResult<()> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        db.delete_hot_words(&req.ids)?;
        Ok(())
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn import_hot_words_file(
    state: State<'_, AppState>,
    req: ImportHotWordsFileReq,
) -> AppResult<HotWordImportResult> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let trimmed = req.path.trim();
        if trimmed.is_empty() {
            return Err(AppError::invalid_arg("Import file path cannot be empty"));
        }
        let path = Path::new(trimmed);
        let meta = fs::metadata(path).map_err(|err| {
            AppError::not_found(format!("Unable to read import file '{trimmed}': {err}"))
        })?;
        if !meta.is_file() {
            return Err(AppError::invalid_arg("Import path must be a regular file"));
        }
        if meta.len() == 0 {
            return Err(AppError::new(
                "emptyFile",
                "Hot word import file cannot be empty",
            ));
        }
        if meta.len() > MAX_IMPORT_FILE_BYTES {
            return Err(AppError::new(
                "fileTooLarge",
                "Hot word import file exceeds the 1 MB limit",
            ));
        }

        let bytes = fs::read(path)?;
        let content = String::from_utf8(bytes).map_err(|_| {
            AppError::new("invalidUtf8", "Hot word import file must be UTF-8 encoded")
        })?;
        db.import_hot_words_from_text(&content)
    })
    .await
    .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::audio::capture::MicTestEmitter;
use crate::audio::capture::MIC_TEST_WAV_FILE;
use crate::audio::devices;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::types::{InputDevice, MicTestAudio, ReadMicTestAudioReq, StartMicTestReq, TestResult};

const ERROR_FILE_NOT_FOUND: &str = "fileNotFound";
/// Upper bound for a 10 s 16 kHz mono 16-bit WAV (~320 KB); 4 MiB leaves generous
/// headroom without allowing unbounded reads.
const MAX_MIC_TEST_AUDIO_BYTES: u64 = 4 * 1024 * 1024;

fn read_mic_test_audio_from_dir(audio_dir: &Path, raw_path: &str) -> AppResult<MicTestAudio> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio path is empty",
        ));
    }

    let canonical_audio_dir = std::fs::canonicalize(audio_dir).map_err(|_| {
        AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio directory does not exist",
        )
    })?;

    let candidate = PathBuf::from(trimmed);
    let resolved = if candidate.is_absolute() {
        candidate
    } else {
        audio_dir.join(candidate)
    };
    let canonical_file = std::fs::canonicalize(&resolved).map_err(|_| {
        AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio file was not found",
        )
    })?;

    if !canonical_file.starts_with(&canonical_audio_dir) {
        return Err(AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio path is outside the application audio directory",
        ));
    }

    let metadata = std::fs::metadata(&canonical_file).map_err(|_| {
        AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio file was not found",
        )
    })?;
    if !metadata.is_file() || metadata.len() > MAX_MIC_TEST_AUDIO_BYTES {
        return Err(AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio file is unavailable",
        ));
    }

    let bytes = std::fs::read(&canonical_file).map_err(|_| {
        AppError::new(
            ERROR_FILE_NOT_FOUND,
            "Microphone test audio file could not be read",
        )
    })?;

    Ok(MicTestAudio { bytes })
}

/// Lists the microphones; WASAPI enumeration runs on the blocking thread pool.
#[tauri::command]
pub async fn list_input_devices() -> AppResult<Vec<InputDevice>> {
    tokio::task::spawn_blocking(devices::list_input_devices)
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
        .map_err(|message| {
            AppError::new(
                "audioUnavailable",
                format!("Failed to list the microphones: {message}"),
            )
        })
}

/// Starts a microphone test (10 s at most). Progress is emitted to the calling
/// window as `mic-test:update`.
#[tauri::command]
pub async fn start_mic_test(
    state: State<'_, AppState>,
    webview: WebviewWindow,
    req: StartMicTestReq,
) -> AppResult<()> {
    let device_id = req
        .device_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let wav_path = state.paths.audio_dir.join(MIC_TEST_WAV_FILE);
    if let Some(parent) = wav_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| AppError::io(format!("Failed to create the audio directory: {err}")))?;
    }

    let sender = webview.clone();
    let emit: MicTestEmitter = Arc::new(move |payload| {
        if let Err(err) = sender.emit("mic-test:update", payload) {
            tracing::warn!(error = %err, "Failed to deliver the microphone test update");
        }
    });

    state
        .dictation
        .begin_mic_test(emit, device_id, wav_path)
        .map_err(|message| AppError::new("micTestBusy", message))
}

/// Ends the running microphone test early.
#[tauri::command]
pub async fn stop_mic_test(state: State<'_, AppState>) -> AppResult<()> {
    state.dictation.stop_mic_test();
    Ok(())
}

/// Reads the WAV file produced by `start_mic_test` for frontend playback.
/// Rejects any path outside the application's own audio directory with `fileNotFound`.
#[tauri::command]
pub async fn read_mic_test_audio(
    state: State<'_, AppState>,
    req: ReadMicTestAudioReq,
) -> AppResult<MicTestAudio> {
    let audio_dir = state.paths.audio_dir.clone();
    tokio::task::spawn_blocking(move || read_mic_test_audio_from_dir(&audio_dir, &req.path))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))?
}

/// Opens the configured (or default) microphone for a moment and reports
/// whether it delivers a signal.
#[tauri::command]
pub async fn check_microphone(state: State<'_, AppState>) -> AppResult<TestResult> {
    let device_id = state.settings_snapshot().input_device_id;
    tokio::task::spawn_blocking(move || devices::check_microphone(device_id.as_deref()))
        .await
        .map_err(|err| AppError::internal(format!("Task join error: {err}")))
}

/// Shows the "default microphone changed" system notification once, so the
/// diagnostics page can show what it looks like. The user asked for it, so it
/// is shown even while a dictation session runs; the automatic notification
/// on a device change is not.
#[tauri::command]
pub async fn preview_microphone_switch_notification(app: AppHandle) -> AppResult<()> {
    tracing::info!("Showing the default microphone notification on request (settings diagnostics)");
    crate::notify::show_mic_change(&app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::{create_test_temp_dir, AppPaths};

    #[test]
    fn read_mic_test_audio_reads_file_inside_audio_dir_and_rejects_outside() {
        let root = create_test_temp_dir("voicedictation_mic_audio_cmd");
        let paths = AppPaths::from_root(&root).expect("create test paths");

        let wav = paths.audio_dir.join(MIC_TEST_WAV_FILE);
        let payload = b"RIFFtestWAVE".to_vec();
        std::fs::write(&wav, &payload).expect("write wav");

        let outside = root.join("outside.wav");
        std::fs::write(&outside, b"secret").expect("write outside");

        let read_ok =
            read_mic_test_audio_from_dir(&paths.audio_dir, wav.to_string_lossy().as_ref())
                .expect("should read mic-test.wav");
        assert_eq!(read_ok.bytes, payload);

        let err_outside =
            read_mic_test_audio_from_dir(&paths.audio_dir, outside.to_string_lossy().as_ref())
                .expect_err("should reject file outside audio_dir");
        assert_eq!(err_outside.code, ERROR_FILE_NOT_FOUND);

        let err_traversal = read_mic_test_audio_from_dir(&paths.audio_dir, "../outside.wav")
            .expect_err("should reject path traversal");
        assert_eq!(err_traversal.code, ERROR_FILE_NOT_FOUND);

        let err_missing = read_mic_test_audio_from_dir(
            &paths.audio_dir,
            paths
                .audio_dir
                .join("missing.wav")
                .to_string_lossy()
                .as_ref(),
        )
        .expect_err("should reject missing file");
        assert_eq!(err_missing.code, ERROR_FILE_NOT_FOUND);

        let _ = std::fs::remove_dir_all(&root);
    }
}

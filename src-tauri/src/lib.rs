pub mod asr;
pub mod audio;
pub mod commands;
pub mod db;
pub mod dictation;
pub mod error;
pub mod export;
pub mod i18n;
pub mod learning;
pub mod logging;
pub mod net;
pub mod notify;
pub mod paths;
pub mod platform;
pub mod processor;
pub mod settings;
pub mod shutdown;
pub mod state;
pub mod tray;
pub mod types;
pub mod win32;
pub mod windows;

use chrono::Utc;
use std::sync::{Arc, Mutex};
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use crate::db::Database;
use crate::logging::{init_tracing, LogStore};
use crate::paths::AppPaths;
use crate::platform::AudioMuter;
use crate::state::AppState;

const AUTOSTART_FLAG: &str = "--autostart";

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        tracing::error!(location = %location, payload = %payload, "Unhandled application panic");
        // The global input hooks are removed only when the hotkey worker
        // thread itself panicked; a panic in any other thread leaves them
        // installed. The audio sessions muted for a session are restored from
        // the persisted list in every case, so the machine is never left with
        // silent applications.
        shutdown::after_panic();
        default_hook(panic_info);
    }));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = AppPaths::resolve().expect("Failed to resolve VoiceDictation data directory");
    let log_store = LogStore::new(paths.logs_dir.clone());
    init_tracing(log_store.clone());
    // Recorded before the panic hook exists: after a panic the muted audio
    // sessions are restored from this file.
    shutdown::set_muted_sessions_path(paths.muted_sessions_path.clone());
    install_panic_hook();

    tracing::info!(
        data_dir = %paths.root_dir.display(),
        logs_dir = %paths.logs_dir.display(),
        "Starting VoiceDictation backend"
    );

    let db = Database::open(&paths.db_path).expect("Failed to initialize SQLite database");
    let (mut loaded_settings, loaded_from_db) = match db.load_settings() {
        Ok(settings) => (settings, true),
        Err(err) => {
            tracing::warn!(error = %err, "Failed to load persisted settings; using defaults");
            (crate::types::Settings::default(), false)
        }
    };
    if loaded_from_db {
        loaded_settings.import_env_to_stored(&db);
    } else {
        tracing::warn!(
            "Skipping environment variable settings import because persisted settings could not be loaded; continuing with runtime env fallbacks"
        );
    }

    // Run startup retention cleanup and remove expired audio recordings
    let now_ms = Utc::now().timestamp_millis();
    match db.cleanup_retention(loaded_settings.history_retention, now_ms) {
        Ok(expired_audio) if !expired_audio.is_empty() => {
            tracing::info!(
                count = expired_audio.len(),
                "Removing expired audio files from startup retention cleanup"
            );
            paths.remove_audio_files(&expired_audio);
        }
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(error = %err, "Startup history retention cleanup failed");
        }
    }

    let launch_at_login = loaded_settings.launch_at_login;
    let hidden_on_launch = loaded_settings.hidden_on_launch;
    let launched_with_autostart = std::env::args().any(|arg| arg == AUTOSTART_FLAG);

    let app_state = AppState::new(paths, db, loaded_settings, log_store);

    tauri::Builder::default()
        // tao's default raw input registration makes Windows stop calling this
        // process's own global keyboard hook while one of its windows has the
        // focus (tauri-apps/wry#1761), so the dictation hotkeys were dead
        // whenever the main window was in front. `Always` removes the
        // registration; nothing in this application reads `DeviceEvent`s.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tracing::info!("Second instance detected; focusing main window");
            let _ = windows::show_main_window(app, None);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_FLAG]),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(app_state)
        .setup(move |app| {
            tray::setup_tray(app.handle())?;
            notify::install_action_handler(app.handle());

            // The recorder window is shown and updated from the Rust session
            // coordinator (hotkey, tray and card starts share one path).
            let state = app.state::<AppState>();
            let learning_handle = learning::start(
                app.handle(),
                state.paths.data_dir.join(learning::STATE_FILE_NAME),
            );
            state.set_learning(learning_handle.clone());

            let paste_sink = Arc::new(win32::Win32PasteSink::new());
            for overlay_label in [windows::WINDOW_RECORDER, windows::WINDOW_TOAST_NOTICE] {
                if let Some(overlay) = app.get_webview_window(overlay_label) {
                    if let Ok(hwnd) = overlay.hwnd() {
                        if let Some(formatted) = win32::foreground::format_hwnd(
                            ::windows::Win32::Foundation::HWND(hwnd.0),
                        ) {
                            paste_sink.register_overlay_handle(formatted);
                        }
                    }
                }
            }
            paste_sink.set_listener(learning::paste_listener(&learning_handle));
            state.set_paste_sink(paste_sink);
            let audio_muter = win32::Win32AudioMuter::new(state.paths.muted_sessions_path.clone());
            match audio_muter.recover_on_startup() {
                Ok(0) => {}
                Ok(count) => {
                    tracing::info!(
                        count,
                        "Recovered muted audio sessions left over from a previous unclean exit"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Failed to recover muted audio sessions from previous run"
                    );
                }
            }
            state.set_audio_muter(audio_muter.clone());
            state.dictation.set_notifier(Some(learning::notifier(
                &learning_handle,
                crate::dictation::TauriNotifier(app.handle().clone()),
            )));
            let initial_hotkeys = state.settings_snapshot().hotkeys;
            let hotkey_manager = win32::HotkeyManager::start(app.handle().clone(), initial_hotkeys);
            state.set_hotkey_manager(hotkey_manager.clone());
            state.add_input_observer(learning::input_observer(&learning_handle));

            let mic_busy_app = app.handle().clone();
            let mic_notify_app = app.handle().clone();
            let mic_watcher = match win32::mic_change::start(
                Box::new(move || mic_busy_app.state::<AppState>().dictation.is_busy()),
                Box::new(move || {
                    if let Err(err) = notify::show_mic_change(&mic_notify_app) {
                        tracing::warn!(
                            error = %err,
                            "Could not show the default microphone change notification"
                        );
                    }
                }),
            ) {
                Ok(watcher) => Some(watcher),
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "Could not start the default microphone change listener"
                    );
                    None
                }
            };

            // Exit and panic cleanup, in this order: stop reacting to input
            // first, stop the learning and audio-device listeners, then give
            // the muted applications their sound back.
            shutdown::register("global-hotkeys", move || {
                if !hotkey_manager.shutdown() {
                    tracing::error!("Global hotkey threads did not stop before the exit time bound");
                }
            });
            shutdown::register("learning", move || {
                if !learning_handle.shutdown() {
                    tracing::error!("Learning thread did not stop before the exit time bound");
                }
            });
            if let Some(watcher) = mic_watcher {
                let watcher_slot = Mutex::new(Some(watcher));
                shutdown::register("mic-change", move || {
                    let watcher = match watcher_slot.lock() {
                        Ok(mut guard) => guard.take(),
                        Err(poisoned) => poisoned.into_inner().take(),
                    };
                    if let Some(watcher) = watcher {
                        if !watcher.stop() {
                            tracing::error!(
                                "Default microphone change listener did not stop before the exit time bound"
                            );
                        }
                    }
                });
            }
            shutdown::register("muted-audio", move || {
                if let Err(err) = audio_muter.restore_all() {
                    tracing::error!(error = %err, "Could not restore audio sessions muted for a session");
                }
            });

            if !(launched_with_autostart && hidden_on_launch) {
                if let Some(main_win) = app.get_webview_window(windows::WINDOW_MAIN) {
                    let _ = main_win.show();
                    let _ = main_win.set_focus();
                }
            } else {
                tracing::info!(
                    "Started via --autostart with hiddenOnLaunch=true; keeping main window hidden"
                );
            }

            if let Err(err) = commands::settings::sync_autostart(app.handle(), launch_at_login) {
                tracing::warn!(error = %err, "Start-at-login setting could not be applied to the system");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let label = window.label();
                if label == windows::WINDOW_MAIN || label == windows::WINDOW_SETTINGS {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            // App
            commands::app::get_app_info,
            commands::app::show_main_window,
            commands::app::hide_main_window,
            commands::app::set_onboarding_active,
            commands::app::open_settings,
            commands::app::hide_settings,
            commands::app::open_external_url,
            commands::app::open_path,
            commands::app::open_windows_microphone_settings,
            commands::app::restart_app,
            commands::app::quit_app,
            // Dictation / Recorder
            commands::dictation::get_dictation_state,
            commands::dictation::start_dictation,
            commands::dictation::stop_dictation,
            commands::dictation::cancel_dictation,
            commands::dictation::retry_dictation,
            commands::dictation::dismiss_dictation_feedback,
            // Windows / Language picker / Toast notice
            commands::windows::set_recorder_passthrough,
            commands::windows::resize_recorder,
            commands::windows::open_language_picker,
            commands::windows::close_language_picker,
            commands::windows::select_target_language,
            commands::windows::dismiss_toast_notice,
            commands::windows::undo_hot_word,
            // Settings
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::update_hotkeys,
            commands::settings::begin_hotkey_capture,
            commands::settings::end_hotkey_capture,
            commands::settings::set_history_retention,
            // Devices
            commands::devices::list_input_devices,
            commands::devices::start_mic_test,
            commands::devices::stop_mic_test,
            commands::devices::read_mic_test_audio,
            commands::devices::check_microphone,
            commands::devices::preview_microphone_switch_notification,
            // History
            commands::history::list_history,
            commands::history::get_history,
            commands::history::delete_history,
            commands::history::clear_history,
            commands::history::export_history_docx,
            commands::history::save_history_audio,
            // Hot words / Dictionary
            commands::hot_words::list_hot_words,
            commands::hot_words::add_hot_words,
            commands::hot_words::update_hot_word,
            commands::hot_words::delete_hot_words,
            commands::hot_words::import_hot_words_file,
            // Usage
            commands::usage::get_usage_overview,
            commands::usage::get_usage_heatmap,
            // Diagnostics
            commands::diagnostics::list_logs,
            commands::diagnostics::clear_log_view,
            commands::diagnostics::open_log_dir,
            commands::diagnostics::export_logs,
            commands::diagnostics::get_connection_diagnostics,
            commands::diagnostics::test_asr_connection,
            commands::diagnostics::test_llm_connection,
        ])
        .build(tauri::generate_context!())
        .expect("Error while running VoiceDictation Tauri application")
        .run(|_app, event| {
            // Normal exit, restart and "quit after the last window" all pass
            // here. The handlers for the quit and restart commands run the
            // same cleanups first; a cleanup runs only once.
            if let tauri::RunEvent::Exit = event {
                shutdown::log_failures(&shutdown::run_all("exit"));
            }
        });
}

//! System tray icon and right-click menu (requirements R39).
//!
//! The menu content is derived from a small pure model ([`TrayModel`]). The
//! model is rebuilt from application state on every dictation state or settings
//! broadcast, and the native menu is only rebuilt when the model actually
//! changed, so the high-frequency level updates of a running session do not
//! touch Win32 menu objects.

use std::sync::{Mutex, MutexGuard};

use tauri::menu::{CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

use crate::error::{AppError, AppResult};
use crate::i18n::{app_display_name, fill_template, tray_copy, TrayCopy};
use crate::state::AppState;
use crate::types::{
    DictationPhase, DictationState, MainPage, Mode, Settings, SettingsTab, UiLanguage,
};
use crate::{commands, dictation, shutdown, windows};

pub const TRAY_ID: &str = "voice-dictation-tray";

/* -------------------------------------------------------------------------- */
/* Pure menu model                                                            */
/* -------------------------------------------------------------------------- */

/// Coarse session state shown in the read-only status row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    /// `Idle`, `Failed` and `Cancelled`: no session work is in progress.
    Ready,
    /// `Connecting` and `Reconnecting`.
    Connecting,
    /// `Recording`.
    Listening,
    /// `Processing`.
    Processing,
    /// `Done`.
    ResultReady,
}

impl TrayStatus {
    pub fn from_phase(phase: DictationPhase) -> Self {
        match phase {
            DictationPhase::Idle | DictationPhase::Failed | DictationPhase::Cancelled => {
                Self::Ready
            }
            DictationPhase::Connecting | DictationPhase::Reconnecting => Self::Connecting,
            DictationPhase::Recording => Self::Listening,
            DictationPhase::Processing => Self::Processing,
            DictationPhase::Done => Self::ResultReady,
        }
    }

    /// `true` while a recording is being set up or is running, which is when
    /// the tray offers "stop" instead of "start" and shows the listening tooltip.
    pub fn is_recording(self) -> bool {
        matches!(self, Self::Connecting | Self::Listening)
    }
}

/// Everything the tray displays. Two equal models produce identical menus, so
/// comparing them tells whether the native menu has to be rebuilt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayModel {
    pub lang: UiLanguage,
    pub status: TrayStatus,
    /// Mode of the current or most recent session; started by the toggle row.
    pub mode: Mode,
    pub dictate_shortcut: Option<String>,
    pub translate_shortcut: Option<String>,
    pub start_at_login: bool,
    pub version: String,
}

impl TrayModel {
    pub fn from_state(
        lang: UiLanguage,
        snapshot: &DictationState,
        settings: &Settings,
        version: String,
    ) -> Self {
        Self {
            lang,
            status: TrayStatus::from_phase(snapshot.phase),
            mode: snapshot.mode,
            dictate_shortcut: first_binding(&settings.hotkeys.dictate, lang),
            translate_shortcut: first_binding(&settings.hotkeys.translate, lang),
            start_at_login: settings.launch_at_login,
            version,
        }
    }
}

/// One row of the right-click menu, in the order of requirements R39.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayItem {
    /// `<product name> · <status>`, read-only.
    Status,
    /// Start the current mode, or stop the running recording.
    ToggleCurrentMode,
    Dictation,
    Translation,
    StartAtLogin,
    GeneralSettings,
    ShortcutSettings,
    PermissionSettings,
    CheckMicrophone,
    /// `<product name> v<version>`, read-only.
    Version,
    OpenDashboard,
    OpenHistory,
    OpenDictionary,
    Restart,
    Quit,
}

impl TrayItem {
    pub fn id(self) -> &'static str {
        match self {
            Self::Status => "tray_status",
            Self::ToggleCurrentMode => "tray_toggle_current_mode",
            Self::Dictation => "tray_dictation",
            Self::Translation => "tray_translation",
            Self::StartAtLogin => "tray_start_at_login",
            Self::GeneralSettings => "tray_general_settings",
            Self::ShortcutSettings => "tray_shortcut_settings",
            Self::PermissionSettings => "tray_permission_settings",
            Self::CheckMicrophone => "tray_check_microphone",
            Self::Version => "tray_version",
            Self::OpenDashboard => "tray_open_dashboard",
            Self::OpenHistory => "tray_open_history",
            Self::OpenDictionary => "tray_open_dictionary",
            Self::Restart => "tray_restart",
            Self::Quit => "tray_quit",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Status,
            Self::ToggleCurrentMode,
            Self::Dictation,
            Self::Translation,
            Self::StartAtLogin,
            Self::GeneralSettings,
            Self::ShortcutSettings,
            Self::PermissionSettings,
            Self::CheckMicrophone,
            Self::Version,
            Self::OpenDashboard,
            Self::OpenHistory,
            Self::OpenDictionary,
            Self::Restart,
            Self::Quit,
        ]
        .into_iter()
        .find(|item| item.id() == id)
    }

    /// The only row rendered as a check mark.
    fn is_check_item(self) -> bool {
        matches!(self, Self::StartAtLogin)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItemView {
    pub item: TrayItem,
    pub text: String,
    pub enabled: bool,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEntry {
    Item(TrayItemView),
    Separator,
}

impl TrayEntry {
    /// Text of an item row; separators have none.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Item(view) => Some(view.text.as_str()),
            Self::Separator => None,
        }
    }
}

/// Label of one canonical hotkey key, matching the frontend `formatHotkey`
/// table so the tray shows the same text as the shortcuts settings page.
pub fn key_label(key: &str, lang: UiLanguage) -> String {
    let named = |zh: &'static str, en: &'static str| match lang {
        UiLanguage::Zh => zh,
        UiLanguage::En => en,
    };
    let mapped = match key {
        "LeftAlt" => Some(named("左 Alt", "Left Alt")),
        "RightAlt" => Some(named("右 Alt", "Right Alt")),
        "Alt" => Some("Alt"),
        "LeftCtrl" => Some(named("左 Ctrl", "Left Ctrl")),
        "RightCtrl" => Some(named("右 Ctrl", "Right Ctrl")),
        "Ctrl" => Some("Ctrl"),
        "LeftShift" => Some(named("左 Shift", "Left Shift")),
        "RightShift" => Some(named("右 Shift", "Right Shift")),
        "Shift" => Some("Shift"),
        "Win" => Some("Win"),
        "LeftWin" => Some(named("左 Win", "Left Win")),
        "RightWin" => Some(named("右 Win", "Right Win")),
        "MouseMiddle" => Some(named("鼠标中键", "Mouse Middle")),
        "MouseSide1" => Some(named("鼠标侧键 1", "Mouse Side 1")),
        "MouseSide2" => Some(named("鼠标侧键 2", "Mouse Side 2")),
        "Space" => Some(named("空格", "Space")),
        "Tab" => Some("Tab"),
        "CapsLock" => Some("CapsLock"),
        "Escape" => Some("Esc"),
        "Enter" => Some("Enter"),
        "Backspace" => Some("Backspace"),
        _ => None,
    };
    if let Some(label) = mapped {
        return label.to_string();
    }
    if let Some(rest) = key.strip_prefix("Key") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_uppercase() {
            return rest.to_string();
        }
    }
    if let Some(rest) = key.strip_prefix("Digit") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            return rest.to_string();
        }
    }
    key.to_string()
}

/// Formats a binding (a list of canonical keys) as shown in the settings UI.
pub fn format_binding(keys: &[String], lang: UiLanguage) -> String {
    keys.iter()
        .map(|key| key_label(key, lang))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Text of the first binding of an action, or `None` when the action has none.
fn first_binding(bindings: &[Vec<String>], lang: UiLanguage) -> Option<String> {
    bindings
        .iter()
        .find(|binding| !binding.is_empty())
        .map(|binding| format_binding(binding, lang))
}

fn mode_row(copy: &TrayCopy, label: &str, shortcut: &Option<String>) -> String {
    let keys = shortcut.as_deref().unwrap_or(copy.no_shortcut);
    format!("{label}{}{keys}", copy.shortcut_separator)
}

fn item(item: TrayItem, text: String, enabled: bool) -> TrayEntry {
    TrayEntry::Item(TrayItemView {
        item,
        text,
        enabled,
        checked: false,
    })
}

/// Rows of the right-click menu in the order of requirements R39.
pub fn tray_entries(model: &TrayModel) -> Vec<TrayEntry> {
    let copy = tray_copy(model.lang);
    let name = app_display_name(model.lang);

    let status_text = match model.status {
        TrayStatus::Ready => copy.status_ready,
        TrayStatus::Connecting => copy.status_connecting,
        TrayStatus::Listening => copy.status_listening,
        TrayStatus::Processing => copy.status_processing,
        TrayStatus::ResultReady => copy.status_result,
    };

    // Rows that start or stop a session do nothing while the transcript is
    // being processed: the recording already ended and a new one is rejected.
    let session_rows_enabled = model.status != TrayStatus::Processing;
    let toggle_text = if model.status.is_recording() {
        copy.stop_dictation
    } else {
        match model.mode {
            Mode::Dictate => copy.start_dictation,
            Mode::Translate => copy.start_translation,
        }
    };

    let version_text = fill_template(
        copy.version_line,
        &[("name", name), ("version", model.version.as_str())],
    );
    let targets = [("name", name)];

    vec![
        item(
            TrayItem::Status,
            fill_template(copy.status_line, &[("name", name), ("status", status_text)]),
            false,
        ),
        item(
            TrayItem::ToggleCurrentMode,
            toggle_text.to_string(),
            session_rows_enabled,
        ),
        TrayEntry::Item(TrayItemView {
            item: TrayItem::Dictation,
            text: mode_row(&copy, copy.dictate, &model.dictate_shortcut),
            enabled: session_rows_enabled,
            checked: false,
        }),
        TrayEntry::Item(TrayItemView {
            item: TrayItem::Translation,
            text: mode_row(&copy, copy.translation, &model.translate_shortcut),
            enabled: session_rows_enabled,
            checked: false,
        }),
        TrayEntry::Item(TrayItemView {
            item: TrayItem::StartAtLogin,
            text: copy.start_at_login.to_string(),
            enabled: true,
            checked: model.start_at_login,
        }),
        TrayEntry::Separator,
        item(
            TrayItem::GeneralSettings,
            copy.general_settings.to_string(),
            true,
        ),
        item(
            TrayItem::ShortcutSettings,
            copy.shortcut_settings.to_string(),
            true,
        ),
        item(
            TrayItem::PermissionSettings,
            copy.permission_settings.to_string(),
            true,
        ),
        item(
            TrayItem::CheckMicrophone,
            copy.check_microphone.to_string(),
            true,
        ),
        TrayEntry::Separator,
        item(TrayItem::Version, version_text, false),
        item(
            TrayItem::OpenDashboard,
            copy.open_dashboard.to_string(),
            true,
        ),
        item(TrayItem::OpenHistory, copy.open_history.to_string(), true),
        item(
            TrayItem::OpenDictionary,
            copy.open_dictionary.to_string(),
            true,
        ),
        item(
            TrayItem::Restart,
            fill_template(copy.restart, &targets),
            true,
        ),
        item(TrayItem::Quit, fill_template(copy.quit, &targets), true),
    ]
}

/// Tooltip: the product name, plus "listening" while a recording runs.
pub fn tray_tooltip(model: &TrayModel) -> String {
    let copy = tray_copy(model.lang);
    if model.status.is_recording() {
        fill_template(
            copy.tooltip_listening,
            &[("name", app_display_name(model.lang))],
        )
    } else {
        copy.tooltip.to_string()
    }
}

/* -------------------------------------------------------------------------- */
/* Native tray                                                                */
/* -------------------------------------------------------------------------- */

/// Model the native menu was last built from; used to skip needless rebuilds.
/// It is only touched on the main thread (see [`refresh`]).
static SHOWN_MODEL: Mutex<Option<TrayModel>> = Mutex::new(None);

fn shown_model() -> MutexGuard<'static, Option<TrayModel>> {
    SHOWN_MODEL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Builds the model from the current application state.
pub fn current_model<R: Runtime>(app: &AppHandle<R>) -> TrayModel {
    let state = app.state::<AppState>();
    let settings = state.settings_snapshot();
    let snapshot = state.dictation_snapshot();
    TrayModel::from_state(
        settings.ui_language,
        &snapshot,
        &settings,
        app.package_info().version.to_string(),
    )
}

pub fn setup_tray<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let model = current_model(app);
    let menu = build_menu(app, &model)?;
    let tooltip = tray_tooltip(&model);
    *shown_model() = Some(model);

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(tooltip)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu_event(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Err(err) = windows::show_main_window(tray.app_handle(), None) {
                    tracing::warn!(error = %err, "Tray click failed to show the main window");
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder
        .build(app)
        .map_err(|err| AppError::window(format!("Failed to build system tray: {err}")))?;

    Ok(())
}

/// Rebuilds the menu and tooltip when anything visible in the tray changed.
///
/// `run_on_main_thread` runs the closure inline on the main thread and queues
/// it otherwise, so the compare-and-rebuild step is always executed serially
/// on the thread that owns the tray, and state broadcasts never wait for it.
pub fn refresh<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let target = app.clone();
    if let Err(err) = app.run_on_main_thread(move || refresh_on_main_thread(&target)) {
        tracing::warn!(error = %err, "Could not queue the tray refresh");
    }
}

fn refresh_on_main_thread<R: Runtime>(app: &AppHandle<R>) {
    let model = current_model(app);
    {
        let mut shown = shown_model();
        if shown.as_ref() == Some(&model) {
            return;
        }
        // Recorded before the menu is built: a failed build is logged and
        // retried on the next change instead of being repeated on every
        // state broadcast.
        *shown = Some(model.clone());
    }
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let tooltip = tray_tooltip(&model);
    match build_menu(app, &model) {
        Ok(menu) => {
            if let Err(err) = tray.set_menu(Some(menu)) {
                tracing::warn!(error = %err, "Failed to replace the tray menu");
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "Failed to build the tray menu");
        }
    }
    if let Err(err) = tray.set_tooltip(Some(tooltip)) {
        tracing::warn!(error = %err, "Failed to update the tray tooltip");
    }
}

/// Hook for `dictation:state` broadcasts.
pub fn on_dictation_state<R: Runtime>(app: &AppHandle<R>, _snapshot: &DictationState) {
    refresh(app);
}

/// Hook for `settings:changed` broadcasts (language, hotkeys, autostart).
pub fn on_settings_changed<R: Runtime>(app: &AppHandle<R>, _settings: &Settings) {
    refresh(app);
}

fn build_menu<R: Runtime>(app: &AppHandle<R>, model: &TrayModel) -> AppResult<Menu<R>> {
    let mut menu = MenuBuilder::new(app);
    for entry in tray_entries(model) {
        let TrayEntry::Item(view) = entry else {
            menu = menu.item(&PredefinedMenuItem::separator(app)?);
            continue;
        };
        if view.item.is_check_item() {
            let check = CheckMenuItemBuilder::with_id(view.item.id(), view.text)
                .enabled(view.enabled)
                .checked(view.checked)
                .build(app)?;
            menu = menu.item(&check);
        } else {
            let normal = MenuItemBuilder::with_id(view.item.id(), view.text)
                .enabled(view.enabled)
                .build(app)?;
            menu = menu.item(&normal);
        }
    }
    Ok(menu.build()?)
}

fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, item_id: &str) {
    let Some(selected) = TrayItem::from_id(item_id) else {
        return;
    };
    match selected {
        TrayItem::Status | TrayItem::Version => {}
        TrayItem::ToggleCurrentMode => {
            let snapshot = app.state::<AppState>().dictation_snapshot();
            if TrayStatus::from_phase(snapshot.phase).is_recording() {
                let state = app.state::<AppState>();
                if let Err(err) = state.dictation.stop() {
                    tracing::warn!(
                        code = %err.code,
                        message = %err.message,
                        "Tray stop request rejected"
                    );
                }
            } else {
                dictation::toggle_from_external(app, snapshot.mode);
            }
        }
        TrayItem::Dictation => dictation::toggle_from_external(app, Mode::Dictate),
        TrayItem::Translation => dictation::toggle_from_external(app, Mode::Translate),
        TrayItem::StartAtLogin => {
            let desired = !app.state::<AppState>().settings_snapshot().launch_at_login;
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = commands::settings::set_launch_at_login(&app, desired).await {
                    tracing::error!(
                        enabled = desired,
                        code = %err.code,
                        message = %err.message,
                        "Tray request to change start-at-login failed"
                    );
                    refresh(&app);
                }
            });
        }
        TrayItem::GeneralSettings => open_settings(app, SettingsTab::General),
        TrayItem::ShortcutSettings => open_settings(app, SettingsTab::Shortcuts),
        // The permissions page runs its own microphone check whenever it is
        // shown, so opening it is what triggers the check.
        TrayItem::PermissionSettings | TrayItem::CheckMicrophone => {
            open_settings(app, SettingsTab::Permissions);
        }
        TrayItem::OpenDashboard => open_main(app, Some(MainPage::Home)),
        TrayItem::OpenHistory => open_main(app, Some(MainPage::History)),
        TrayItem::OpenDictionary => open_main(app, Some(MainPage::Dictionary)),
        TrayItem::Restart => {
            shutdown::log_failures(&shutdown::run_all("tray restart"));
            app.restart();
        }
        TrayItem::Quit => {
            shutdown::log_failures(&shutdown::run_all("tray quit"));
            app.exit(0);
        }
    }
}

fn open_settings<R: Runtime>(app: &AppHandle<R>, tab: SettingsTab) {
    if let Err(err) = windows::open_settings_window(app, tab) {
        tracing::warn!(error = %err, "Tray failed to open the settings window");
    }
}

fn open_main<R: Runtime>(app: &AppHandle<R>, page: Option<MainPage>) {
    if let Err(err) = windows::show_main_window(app, page) {
        tracing::warn!(error = %err, "Tray failed to show the main window");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::HotkeyConfig;

    fn entry_texts(entries: &[TrayEntry]) -> Vec<Option<&str>> {
        entries.iter().map(TrayEntry::text).collect()
    }

    fn items(entries: &[TrayEntry]) -> Vec<TrayItemView> {
        entries
            .iter()
            .filter_map(|entry| match entry {
                TrayEntry::Item(view) => Some(view.clone()),
                TrayEntry::Separator => None,
            })
            .collect()
    }

    fn model(lang: UiLanguage, phase: DictationPhase) -> TrayModel {
        let mut snapshot = DictationState::idle();
        snapshot.phase = phase;
        TrayModel::from_state(lang, &snapshot, &Settings::default(), "1.2.3".to_string())
    }

    #[test]
    fn menu_order_and_labels_follow_r39_in_chinese() {
        let model = model(UiLanguage::Zh, DictationPhase::Idle);
        let entries = tray_entries(&model);
        assert_eq!(
            entry_texts(&entries),
            vec![
                Some("语音听写 · 就绪"),
                Some("开始语音润色"),
                Some("语音润色\u{3000}右 Alt"),
                Some("语音翻译\u{3000}右 Alt + 右 Shift"),
                Some("开机自动启动"),
                None,
                Some("通用设置"),
                Some("快捷键设置"),
                Some("权限设置"),
                Some("检查麦克风"),
                None,
                Some("语音听写 v1.2.3"),
                Some("打开工作台"),
                Some("历史记录"),
                Some("常用语"),
                Some("重新启动 语音听写"),
                Some("退出 语音听写"),
            ]
        );
    }

    #[test]
    fn menu_order_and_labels_follow_r39_in_english() {
        let model = model(UiLanguage::En, DictationPhase::Idle);
        let entries = tray_entries(&model);
        assert_eq!(
            entry_texts(&entries),
            vec![
                Some("VoiceDictation · Ready"),
                Some("Start Dictation"),
                Some("Dictation  Right Alt"),
                Some("Translation  Right Alt + Right Shift"),
                Some("Start at login"),
                None,
                Some("General Settings"),
                Some("Shortcut Settings"),
                Some("Permission Settings"),
                Some("Check Microphone"),
                None,
                Some("VoiceDictation v1.2.3"),
                Some("Open Dashboard"),
                Some("History"),
                Some("Vocabulary"),
                Some("Restart VoiceDictation"),
                Some("Quit VoiceDictation"),
            ]
        );
    }

    #[test]
    fn item_order_and_separators_are_the_same_for_both_languages() {
        let zh = tray_entries(&model(UiLanguage::Zh, DictationPhase::Idle));
        let en = tray_entries(&model(UiLanguage::En, DictationPhase::Idle));
        let shape = |entries: &[TrayEntry]| -> Vec<Option<TrayItem>> {
            entries
                .iter()
                .map(|entry| match entry {
                    TrayEntry::Item(view) => Some(view.item),
                    TrayEntry::Separator => None,
                })
                .collect()
        };
        assert_eq!(shape(&zh), shape(&en));
        assert_eq!(
            shape(&zh),
            vec![
                Some(TrayItem::Status),
                Some(TrayItem::ToggleCurrentMode),
                Some(TrayItem::Dictation),
                Some(TrayItem::Translation),
                Some(TrayItem::StartAtLogin),
                None,
                Some(TrayItem::GeneralSettings),
                Some(TrayItem::ShortcutSettings),
                Some(TrayItem::PermissionSettings),
                Some(TrayItem::CheckMicrophone),
                None,
                Some(TrayItem::Version),
                Some(TrayItem::OpenDashboard),
                Some(TrayItem::OpenHistory),
                Some(TrayItem::OpenDictionary),
                Some(TrayItem::Restart),
                Some(TrayItem::Quit),
            ]
        );
    }

    #[test]
    fn status_row_and_tooltip_follow_the_session_phase() {
        let cases = [
            (DictationPhase::Idle, "就绪"),
            (DictationPhase::Connecting, "正在连接"),
            (DictationPhase::Recording, "正在聆听"),
            (DictationPhase::Reconnecting, "正在连接"),
            (DictationPhase::Processing, "正在处理"),
            (DictationPhase::Done, "结果已生成"),
            (DictationPhase::Failed, "就绪"),
            (DictationPhase::Cancelled, "就绪"),
        ];
        for (phase, expected) in cases {
            let model = model(UiLanguage::Zh, phase);
            let entries = tray_entries(&model);
            assert_eq!(
                entries[0].text(),
                Some(format!("语音听写 · {expected}").as_str())
            );
            assert_eq!(
                tray_tooltip(&model),
                if matches!(
                    phase,
                    DictationPhase::Connecting
                        | DictationPhase::Recording
                        | DictationPhase::Reconnecting
                ) {
                    "语音听写 正在聆听"
                } else {
                    "语音听写"
                },
                "tooltip for {phase:?}"
            );
        }
        assert_eq!(
            tray_tooltip(&model(UiLanguage::En, DictationPhase::Recording)),
            "VoiceDictation is listening"
        );
    }

    #[test]
    fn toggle_row_stops_while_recording_and_starts_the_current_mode_otherwise() {
        let recording = items(&tray_entries(&model(
            UiLanguage::Zh,
            DictationPhase::Recording,
        )));
        assert_eq!(recording[1].text, "停止语音输入");
        assert!(recording[1].enabled);

        let translate = {
            let mut snapshot = DictationState::idle();
            snapshot.mode = Mode::Translate;
            TrayModel::from_state(
                UiLanguage::Zh,
                &snapshot,
                &Settings::default(),
                String::new(),
            )
        };
        let idle = items(&tray_entries(&translate));
        assert_eq!(idle[1].text, "开始语音翻译");
        assert!(idle[1].enabled);

        let processing = items(&tray_entries(&model(
            UiLanguage::En,
            DictationPhase::Processing,
        )));
        assert_eq!(
            processing[1].text, "Start Dictation",
            "processing is not a recording; the row offers the next start"
        );
        assert!(!processing[1].enabled);
        assert!(
            !processing[2].enabled,
            "dictation row is disabled while processing"
        );
        assert!(
            !processing[3].enabled,
            "translation row is disabled while processing"
        );

        let connecting = items(&tray_entries(&model(
            UiLanguage::En,
            DictationPhase::Connecting,
        )));
        assert_eq!(connecting[1].text, "Stop Dictation");
        assert!(connecting[1].enabled);
    }

    #[test]
    fn read_only_rows_are_disabled_and_only_autostart_is_a_check_item() {
        let settings = Settings {
            launch_at_login: false,
            ..Settings::default()
        };
        let on = Settings {
            launch_at_login: true,
            ..Settings::default()
        };
        let views = items(&tray_entries(&TrayModel::from_state(
            UiLanguage::Zh,
            &DictationState::idle(),
            &settings,
            String::new(),
        )));
        assert!(!views[0].enabled, "status row is read-only");
        assert!(!views[9].enabled, "version row is read-only");
        assert_eq!(views[9].item, TrayItem::Version);
        assert!(!views[4].checked);
        assert!(!views[4].item.is_check_item() || views[4].item == TrayItem::StartAtLogin);
        assert_eq!(
            views
                .iter()
                .filter(|view| view.item.is_check_item())
                .map(|view| view.item)
                .collect::<Vec<_>>(),
            vec![TrayItem::StartAtLogin]
        );

        let views_on = items(&tray_entries(&TrayModel::from_state(
            UiLanguage::Zh,
            &DictationState::idle(),
            &on,
            String::new(),
        )));
        assert!(views_on[4].checked);
    }

    #[test]
    fn mode_rows_show_the_first_binding_or_the_missing_shortcut_text() {
        let settings = Settings {
            hotkeys: HotkeyConfig {
                dictate: vec![vec!["F9".to_string()], vec!["RightAlt".to_string()]],
                translate: vec![],
            },
            ..Settings::default()
        };
        let views = items(&tray_entries(&TrayModel::from_state(
            UiLanguage::Zh,
            &DictationState::idle(),
            &settings,
            String::new(),
        )));
        assert_eq!(views[2].text, "语音润色\u{3000}F9");
        assert_eq!(views[3].text, "语音翻译\u{3000}未设置快捷键");
    }

    #[test]
    fn key_labels_match_the_settings_page_format() {
        assert_eq!(key_label("RightAlt", UiLanguage::Zh), "右 Alt");
        assert_eq!(key_label("RightAlt", UiLanguage::En), "Right Alt");
        assert_eq!(key_label("KeyA", UiLanguage::Zh), "A");
        assert_eq!(key_label("Digit1", UiLanguage::En), "1");
        assert_eq!(key_label("MouseSide1", UiLanguage::Zh), "鼠标侧键 1");
        assert_eq!(key_label("Escape", UiLanguage::En), "Esc");
        assert_eq!(key_label("F9", UiLanguage::Zh), "F9");
        assert_eq!(
            key_label("Keyboard-Layout", UiLanguage::Zh),
            "Keyboard-Layout"
        );
        assert_eq!(
            format_binding(
                &["RightAlt".to_string(), "RightShift".to_string()],
                UiLanguage::En
            ),
            "Right Alt + Right Shift"
        );
    }

    #[test]
    fn every_item_id_round_trips() {
        for item in [
            TrayItem::Status,
            TrayItem::ToggleCurrentMode,
            TrayItem::Dictation,
            TrayItem::Translation,
            TrayItem::StartAtLogin,
            TrayItem::GeneralSettings,
            TrayItem::ShortcutSettings,
            TrayItem::PermissionSettings,
            TrayItem::CheckMicrophone,
            TrayItem::Version,
            TrayItem::OpenDashboard,
            TrayItem::OpenHistory,
            TrayItem::OpenDictionary,
            TrayItem::Restart,
            TrayItem::Quit,
        ] {
            assert_eq!(TrayItem::from_id(item.id()), Some(item));
        }
        assert_eq!(TrayItem::from_id("unknown"), None);
    }
}

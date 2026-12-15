//! Windows system notifications.
//!
//! Uses `tauri-plugin-notification`, whose desktop backend turns the actions
//! of a registered action type into the buttons of the toast. A button click
//! reaches the handler installed with [`install_action_handler`] inside the
//! running process; no registry key is written.

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_notification::{Action, ActionType, NotificationExt};

use crate::error::{AppError, AppResult};
use crate::i18n::{self, MicChangeCopy};
use crate::state::AppState;
use crate::types::{SettingsTab, UiLanguage};
use crate::windows;

/// Identifier of the action type of the microphone switch notification.
pub const MIC_CHANGE_ACTION_TYPE: &str = "io.voicedictation.notification.micChanged";

/// Identifier of the button that opens the general settings page.
pub const ACTION_OPEN_SETTINGS: &str = "openSettings";

/// Texts of the notification shown when the system default microphone changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicChangeNotification {
    pub title: String,
    pub body: String,
    pub button: String,
}

/// Builds the notification content for the interface language.
pub fn mic_change_notification(lang: UiLanguage) -> MicChangeNotification {
    let MicChangeCopy {
        body,
        open_settings,
    } = i18n::mic_change_copy(lang);
    MicChangeNotification {
        title: i18n::app_display_name(lang).to_string(),
        body: body.to_string(),
        button: open_settings.to_string(),
    }
}

/// Action type carrying the single "open settings" button.
fn mic_change_action_type(lang: UiLanguage) -> ActionType {
    ActionType::builder(MIC_CHANGE_ACTION_TYPE)
        .actions(vec![Action::builder(
            ACTION_OPEN_SETTINGS,
            i18n::mic_change_copy(lang).open_settings,
        )
        .build()])
        .build()
}

/// Whether a notification action id is the "open settings" button.
pub fn is_open_settings_action(action_id: &str) -> bool {
    action_id == ACTION_OPEN_SETTINGS
}

/// Installs the handler for notification buttons. Call once at startup;
/// without a handler the plugin does not show the buttons at all.
pub fn install_action_handler<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    if let Err(err) = app.notification().on_action(move |performed| {
        if !is_open_settings_action(performed.action_id()) {
            return;
        }
        tracing::info!("Notification button clicked: open the general settings page");
        if let Err(err) = windows::open_settings_window(&handle, SettingsTab::General) {
            tracing::error!(error = %err, "Could not open the settings window from the notification");
        }
    }) {
        tracing::error!(error = %err, "Could not install the notification action handler");
    }
}

/// Shows the "default microphone changed" notification.
///
/// The action type is registered again before every notification, so the
/// button label follows the current interface language ("a type registered
/// again replaces the previous one").
pub fn show_mic_change<R: Runtime>(app: &AppHandle<R>) -> AppResult<()> {
    let lang = app.state::<AppState>().settings_snapshot().ui_language;
    let content = mic_change_notification(lang);
    app.notification()
        .register_action_types(vec![mic_change_action_type(lang)])
        .map_err(|err| AppError::internal(format!("notification action types: {err}")))?;
    app.notification()
        .builder()
        .title(content.title)
        .body(content.body)
        .action_type_id(MIC_CHANGE_ACTION_TYPE)
        .show()
        .map_err(|err| AppError::internal(format!("show notification: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notification_follows_the_interface_language() {
        let zh = mic_change_notification(UiLanguage::Zh);
        assert_eq!(zh.title, "语音听写");
        assert_eq!(zh.body, "系统默认麦克风已切换");
        assert_eq!(zh.button, "打开设置");
        let en = mic_change_notification(UiLanguage::En);
        assert_eq!(en.title, "VoiceDictation");
        assert_eq!(en.body, "Default microphone changed");
        assert_eq!(en.button, "Open settings");
    }

    #[test]
    fn the_action_type_has_one_button_that_opens_the_settings() {
        let action_type = mic_change_action_type(UiLanguage::En);
        assert_eq!(action_type.id(), MIC_CHANGE_ACTION_TYPE);
        assert_eq!(action_type.actions().len(), 1);
        assert_eq!(action_type.actions()[0].id(), ACTION_OPEN_SETTINGS);
        assert_eq!(action_type.actions()[0].title(), "Open settings");
        assert!(is_open_settings_action(ACTION_OPEN_SETTINGS));
        assert!(!is_open_settings_action("tap"));
        assert!(!is_open_settings_action(""));
    }

    #[test]
    fn the_button_label_changes_with_the_language() {
        let zh = mic_change_action_type(UiLanguage::Zh);
        assert_eq!(zh.actions()[0].title(), "打开设置");
    }
}

use crate::types::UiLanguage;

/// Bilingual copy owned by the Rust layer (tray menu and tooltip, see
/// requirements R39). Templates use `{name}` and `{version}` placeholders that
/// the tray module fills in.
pub struct TrayCopy {
    /// Tooltip while no recording is active.
    pub tooltip: &'static str,
    /// Tooltip while a recording is active: `<product name> 正在聆听`.
    pub tooltip_listening: &'static str,
    /// `<产品名> · <状态>`.
    pub status_line: &'static str,
    /// `<产品名> v<版本>`.
    pub version_line: &'static str,
    pub status_ready: &'static str,
    pub status_connecting: &'static str,
    pub status_listening: &'static str,
    pub status_processing: &'static str,
    pub status_result: &'static str,
    pub start_dictation: &'static str,
    pub start_translation: &'static str,
    pub stop_dictation: &'static str,
    pub dictate: &'static str,
    pub translation: &'static str,
    pub no_shortcut: &'static str,
    /// Text placed between a mode name and its shortcut inside one menu row.
    pub shortcut_separator: &'static str,
    pub start_at_login: &'static str,
    pub general_settings: &'static str,
    pub shortcut_settings: &'static str,
    pub permission_settings: &'static str,
    pub check_microphone: &'static str,
    pub open_dashboard: &'static str,
    pub open_history: &'static str,
    /// Tray row that shows the main window on its dictionary page: `常用语`.
    pub open_dictionary: &'static str,
    /// `重新启动 {name}`.
    pub restart: &'static str,
    /// `退出 {name}`.
    pub quit: &'static str,
}

pub fn app_display_name(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "语音听写",
        UiLanguage::En => "VoiceDictation",
    }
}

pub fn tray_copy(lang: UiLanguage) -> TrayCopy {
    match lang {
        UiLanguage::Zh => TrayCopy {
            tooltip: "语音听写",
            tooltip_listening: "{name} 正在聆听",
            status_line: "{name} · {status}",
            version_line: "{name} v{version}",
            status_ready: "就绪",
            status_connecting: "正在连接",
            status_listening: "正在聆听",
            status_processing: "正在处理",
            status_result: "结果已生成",
            start_dictation: "开始语音润色",
            start_translation: "开始语音翻译",
            stop_dictation: "停止语音输入",
            dictate: "语音润色",
            translation: "语音翻译",
            no_shortcut: "未设置快捷键",
            shortcut_separator: "\u{3000}",
            start_at_login: "开机自动启动",
            general_settings: "通用设置",
            shortcut_settings: "快捷键设置",
            permission_settings: "权限设置",
            check_microphone: "检查麦克风",
            open_dashboard: "打开工作台",
            open_history: "历史记录",
            open_dictionary: "常用语",
            restart: "重新启动 {name}",
            quit: "退出 {name}",
        },
        UiLanguage::En => TrayCopy {
            tooltip: "VoiceDictation",
            tooltip_listening: "{name} is listening",
            status_line: "{name} · {status}",
            version_line: "{name} v{version}",
            status_ready: "Ready",
            status_connecting: "Connecting",
            status_listening: "Listening",
            status_processing: "Processing",
            status_result: "Result ready",
            start_dictation: "Start Dictation",
            start_translation: "Start Translation",
            stop_dictation: "Stop Dictation",
            dictate: "Dictation",
            translation: "Translation",
            no_shortcut: "No shortcut set",
            shortcut_separator: "  ",
            start_at_login: "Start at login",
            general_settings: "General Settings",
            shortcut_settings: "Shortcut Settings",
            permission_settings: "Permission Settings",
            check_microphone: "Check Microphone",
            open_dashboard: "Open Dashboard",
            open_history: "History",
            open_dictionary: "Vocabulary",
            restart: "Restart {name}",
            quit: "Quit {name}",
        },
    }
}

/// Replaces `{key}` placeholders in a tray template with their values.
pub fn fill_template(template: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(template.to_string(), |text, (key, value)| {
            text.replace(&format!("{{{key}}}"), value)
        })
}

pub fn log_export_dialog_title(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "导出诊断日志",
        UiLanguage::En => "Export Diagnostic Logs",
    }
}

pub fn history_export_dialog_title(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "导出历史记录",
        UiLanguage::En => "Export History Records",
    }
}

pub fn save_audio_dialog_title(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "保存录音",
        UiLanguage::En => "Save Recording",
    }
}

/// Texts of the Windows system notification for a changed default microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicChangeCopy {
    /// Notification body.
    pub body: &'static str,
    /// Label of the notification button that opens the general settings page.
    pub open_settings: &'static str,
}

/// Copy of the notification shown when the system default microphone changed.
pub fn mic_change_copy(lang: UiLanguage) -> MicChangeCopy {
    match lang {
        UiLanguage::Zh => MicChangeCopy {
            body: "系统默认麦克风已切换",
            open_settings: "打开设置",
        },
        UiLanguage::En => MicChangeCopy {
            body: "Default microphone changed",
            open_settings: "Open settings",
        },
    }
}

/// Sentence of the typing hint; `{hotkey}` is replaced with the displayed hotkey.
pub fn typing_hint_template(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Zh => "按 `{hotkey}` 开始说话",
        UiLanguage::En => "Press `{hotkey}` to start speaking",
    }
}

/// Text of the hot word notice when exactly one word was added to the dictionary.
pub fn hot_word_added_one(lang: UiLanguage, word: &str) -> String {
    match lang {
        UiLanguage::Zh => format!("「{word}」已加入词典"),
        UiLanguage::En => format!("\"{word}\" added to the dictionary"),
    }
}

/// Text of the hot word notice when several words were added to the dictionary.
pub fn hot_word_added_many(lang: UiLanguage, count: usize) -> String {
    match lang {
        UiLanguage::Zh => format!("已识别 ({count}个) 词汇，将自动加入到词典"),
        UiLanguage::En => format!("{count} words recognized; they will be added to the dictionary"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mic_change_copy_follows_the_original_wording() {
        let zh = mic_change_copy(UiLanguage::Zh);
        assert_eq!(zh.body, "系统默认麦克风已切换");
        assert_eq!(zh.open_settings, "打开设置");
        let en = mic_change_copy(UiLanguage::En);
        assert_eq!(en.body, "Default microphone changed");
        assert_eq!(en.open_settings, "Open settings");
    }

    #[test]
    fn typing_hint_template_has_the_hotkey_placeholder() {
        assert_eq!(
            fill_template(
                typing_hint_template(UiLanguage::Zh),
                &[("hotkey", "右 Alt")]
            ),
            "按 `右 Alt` 开始说话"
        );
        assert!(typing_hint_template(UiLanguage::En).contains("{hotkey}"));
    }

    #[test]
    fn hot_word_texts_name_the_word_or_the_count() {
        assert_eq!(
            hot_word_added_one(UiLanguage::Zh, "闽南语"),
            "「闽南语」已加入词典"
        );
        assert_eq!(
            hot_word_added_many(UiLanguage::Zh, 3),
            "已识别 (3个) 词汇，将自动加入到词典"
        );
        assert!(hot_word_added_many(UiLanguage::En, 3).starts_with("3 words"));
    }
}

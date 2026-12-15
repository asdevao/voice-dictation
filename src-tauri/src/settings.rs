use std::collections::HashSet;

use serde_json::Value;

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::types::{
    AsrConfig, FinishTipShown, HistoryRetention, HotkeyBinding, HotkeyConfig, LlmConfig,
    PunctuationMode, ResultDisplayMode, Settings, ThemeSetting, UiLanguage,
};

pub const ENV_ASR_URL: &str = "VOICEDICTATION_ASR_URL";
pub const ENV_ASR_USER_ID: &str = "VOICEDICTATION_ASR_USER_ID";
pub const ENV_ASR_USERID_LEGACY: &str = "VOICEDICTATION_ASR_USERID";
pub const ENV_ASR_TOKEN: &str = "VOICEDICTATION_ASR_TOKEN";
pub const ENV_LLM_BASE_URL: &str = "VOICEDICTATION_LLM_BASE_URL";
pub const ENV_LLM_API_KEY: &str = "VOICEDICTATION_LLM_API_KEY";
pub const ENV_LLM_POLISH_MODEL: &str = "VOICEDICTATION_LLM_POLISH_MODEL";
pub const ENV_LLM_TRANSLATE_MODEL: &str = "VOICEDICTATION_LLM_TRANSLATE_MODEL";
pub const ENV_LLM_MODEL: &str = "VOICEDICTATION_LLM_MODEL";

const MIN_TYPING_BASELINE_CPM: u32 = 1;
const MAX_TYPING_BASELINE_CPM: u32 = 500;
const MIN_BINDINGS_PER_ACTION: usize = 1;
const MAX_BINDINGS_PER_ACTION: usize = 3;
const MAX_KEYS_PER_BINDING: usize = 3;

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            dictate: vec![vec!["RightAlt".to_string()]],
            translate: vec![vec!["RightAlt".to_string(), "RightShift".to_string()]],
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeSetting::System,
            ui_language: UiLanguage::Zh,
            polish_enabled: true,
            target_language: "en".to_string(),
            auto_paste: true,
            punctuation_mode: PunctuationMode::Smart,
            show_live_transcript: false,
            result_display: ResultDisplayMode::Translation,
            launch_at_login: true,
            hidden_on_launch: true,
            onboarding_completed: false,
            input_device_id: None,
            interaction_sounds: true,
            mute_other_audio: true,
            terminal_paste_workaround: true,
            auto_learn_hot_words: true,
            typing_hint_enabled: true,
            typing_baseline_cpm: 40,
            history_retention: HistoryRetention::Forever,
            hotkeys: HotkeyConfig::default(),
            asr: AsrConfig::default(),
            llm: LlmConfig::default(),
            finish_tip_shown: FinishTipShown::default(),
        }
    }
}

impl Settings {
    /// Applies `VOICEDICTATION_*` environment variable fallbacks ONLY when the
    /// corresponding stored setting string is empty.
    pub fn apply_env_fallbacks(&mut self) {
        self.apply_env_fallbacks_with(|key| std::env::var(key).ok());
    }

    pub fn apply_env_fallbacks_with<F>(&mut self, lookup: F)
    where
        F: Fn(&str) -> Option<String>,
    {
        let _ = self.fill_empty_from_env_with(lookup);
    }

    /// Fills empty ASR/LLM fields from `lookup` using the environment-variable
    /// fallback rules and returns the names of the fields that were populated.
    pub fn fill_empty_from_env_with<F>(&mut self, lookup: F) -> Vec<&'static str>
    where
        F: Fn(&str) -> Option<String>,
    {
        let get_non_empty = |key: &str| -> Option<String> {
            lookup(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let mut filled = Vec::new();

        if self.asr.url.trim().is_empty() {
            if let Some(v) = get_non_empty(ENV_ASR_URL) {
                self.asr.url = v;
                filled.push("asr.url");
            }
        }
        if self.asr.user_id.trim().is_empty() {
            if let Some(v) =
                get_non_empty(ENV_ASR_USER_ID).or_else(|| get_non_empty(ENV_ASR_USERID_LEGACY))
            {
                self.asr.user_id = v;
                filled.push("asr.userId");
            }
        }
        if self.asr.token.trim().is_empty() {
            if let Some(v) = get_non_empty(ENV_ASR_TOKEN) {
                self.asr.token = v;
                filled.push("asr.token");
            }
        }
        if self.llm.base_url.trim().is_empty() {
            if let Some(v) = get_non_empty(ENV_LLM_BASE_URL) {
                self.llm.base_url = v;
                filled.push("llm.baseUrl");
            }
        }
        if self.llm.api_key.trim().is_empty() {
            if let Some(v) = get_non_empty(ENV_LLM_API_KEY) {
                self.llm.api_key = v;
                filled.push("llm.apiKey");
            }
        }
        if self.llm.polish_model.trim().is_empty() {
            if let Some(v) =
                get_non_empty(ENV_LLM_POLISH_MODEL).or_else(|| get_non_empty(ENV_LLM_MODEL))
            {
                self.llm.polish_model = v;
                filled.push("llm.polishModel");
            }
        }
        if self.llm.translate_model.trim().is_empty() {
            if let Some(v) =
                get_non_empty(ENV_LLM_TRANSLATE_MODEL).or_else(|| get_non_empty(ENV_LLM_MODEL))
            {
                self.llm.translate_model = v;
                filled.push("llm.translateModel");
            }
        }

        filled
    }

    /// Imports empty ASR/LLM fields from process environment variables into
    /// persisted settings via `Database::save_settings`.
    ///
    /// Existing non-empty stored values are never overwritten. When nothing is
    /// imported, nothing is written to the database. On save failure, logs a
    /// warning and leaves `self` unchanged so startup continues with the
    /// existing runtime fallback behavior.
    pub fn import_env_to_stored(&mut self, db: &Database) -> Vec<&'static str> {
        self.import_env_to_stored_with(|key| std::env::var(key).ok(), |next| db.save_settings(next))
    }

    pub fn import_env_to_stored_with<F, S>(&mut self, lookup: F, save: S) -> Vec<&'static str>
    where
        F: Fn(&str) -> Option<String>,
        S: FnOnce(&Settings) -> AppResult<()>,
    {
        let mut candidate = self.clone();
        let imported_fields = candidate.fill_empty_from_env_with(lookup);
        if imported_fields.is_empty() {
            return imported_fields;
        }

        match save(&candidate) {
            Ok(()) => {
                *self = candidate;
                tracing::info!(
                    fields = %imported_fields.join(", "),
                    "Imported empty service settings from environment variables"
                );
                imported_fields
            }
            Err(err) => {
                tracing::warn!(
                    fields = %imported_fields.join(", "),
                    error = %err,
                    "Failed to persist service settings imported from environment variables; continuing with runtime env fallbacks"
                );
                Vec::new()
            }
        }
    }

    /// Validates and applies a partial JSON patch to a clone of `self`.
    /// Rejects `hotkeys` modifications (which must go through `update_hotkeys`),
    /// unknown fields, and out-of-range values. Atomic: leaves `self` unchanged on error.
    pub fn apply_patch(&mut self, patch: &Value) -> AppResult<()> {
        let map = patch
            .as_object()
            .ok_or_else(|| AppError::invalid_arg("Settings patch must be a JSON object"))?;

        let mut next = self.clone();

        for (key, value) in map {
            match key.as_str() {
                "hotkeys" => {
                    return Err(AppError::invalid_arg(
                        "hotkeys cannot be modified via update_settings; use update_hotkeys",
                    ));
                }
                "theme" => {
                    next.theme = serde_json::from_value(value.clone())
                        .map_err(|_| AppError::invalid_arg("Invalid value for theme"))?;
                }
                "uiLanguage" => {
                    next.ui_language = serde_json::from_value(value.clone())
                        .map_err(|_| AppError::invalid_arg("Invalid value for uiLanguage"))?;
                }
                "polishEnabled" => {
                    next.polish_enabled = expect_bool(value, "polishEnabled")?;
                }
                "targetLanguage" => {
                    let code = expect_str(value, "targetLanguage")?;
                    next.target_language = validate_language_code(code)?;
                }
                "autoPaste" => {
                    next.auto_paste = expect_bool(value, "autoPaste")?;
                }
                "punctuationMode" => {
                    next.punctuation_mode = serde_json::from_value(value.clone())
                        .map_err(|_| AppError::invalid_arg("Invalid value for punctuationMode"))?;
                }
                "showLiveTranscript" => {
                    next.show_live_transcript = expect_bool(value, "showLiveTranscript")?;
                }
                "resultDisplay" => {
                    next.result_display = serde_json::from_value(value.clone())
                        .map_err(|_| AppError::invalid_arg("Invalid value for resultDisplay"))?;
                }
                "launchAtLogin" => {
                    next.launch_at_login = expect_bool(value, "launchAtLogin")?;
                }
                "hiddenOnLaunch" => {
                    next.hidden_on_launch = expect_bool(value, "hiddenOnLaunch")?;
                }
                "onboardingCompleted" => {
                    next.onboarding_completed = expect_bool(value, "onboardingCompleted")?;
                }
                "inputDeviceId" => {
                    if value.is_null() {
                        next.input_device_id = None;
                    } else {
                        let s = expect_str(value, "inputDeviceId")?.trim().to_string();
                        next.input_device_id = if s.is_empty() { None } else { Some(s) };
                    }
                }
                "interactionSounds" => {
                    next.interaction_sounds = expect_bool(value, "interactionSounds")?;
                }
                "muteOtherAudio" => {
                    next.mute_other_audio = expect_bool(value, "muteOtherAudio")?;
                }
                "terminalPasteWorkaround" => {
                    next.terminal_paste_workaround = expect_bool(value, "terminalPasteWorkaround")?;
                }
                "autoLearnHotWords" => {
                    next.auto_learn_hot_words = expect_bool(value, "autoLearnHotWords")?;
                }
                "typingHintEnabled" => {
                    next.typing_hint_enabled = expect_bool(value, "typingHintEnabled")?;
                }
                "typingBaselineCpm" => {
                    let num = value.as_u64().ok_or_else(|| {
                        AppError::invalid_arg("typingBaselineCpm must be a positive integer")
                    })?;
                    let cpm = u32::try_from(num)
                        .map_err(|_| AppError::invalid_arg("typingBaselineCpm is out of range"))?;
                    if !(MIN_TYPING_BASELINE_CPM..=MAX_TYPING_BASELINE_CPM).contains(&cpm) {
                        return Err(AppError::invalid_arg(format!(
                            "typingBaselineCpm must be between {MIN_TYPING_BASELINE_CPM} and {MAX_TYPING_BASELINE_CPM}"
                        )));
                    }
                    next.typing_baseline_cpm = cpm;
                }
                "historyRetention" => {
                    next.history_retention = serde_json::from_value(value.clone())
                        .map_err(|_| AppError::invalid_arg("Invalid value for historyRetention"))?;
                }
                "asr" => {
                    apply_asr_patch(&mut next.asr, value)?;
                }
                "llm" => {
                    apply_llm_patch(&mut next.llm, value)?;
                }
                "finishTipShown" => {
                    apply_finish_tip_patch(&mut next.finish_tip_shown, value)?;
                }
                unknown => {
                    return Err(AppError::invalid_arg(format!(
                        "Unknown setting field: {unknown}"
                    )));
                }
            }
        }

        *self = next;
        Ok(())
    }
}

pub fn validate_language_code(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err(AppError::invalid_arg(
            "targetLanguage must be a non-empty language code (1-32 chars)",
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::invalid_arg(
            "targetLanguage contains invalid characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn expect_bool(value: &Value, field: &str) -> AppResult<bool> {
    value
        .as_bool()
        .ok_or_else(|| AppError::invalid_arg(format!("{field} must be a boolean")))
}

fn expect_str<'a>(value: &'a Value, field: &str) -> AppResult<&'a str> {
    value
        .as_str()
        .ok_or_else(|| AppError::invalid_arg(format!("{field} must be a string")))
}

fn apply_asr_patch(target: &mut AsrConfig, value: &Value) -> AppResult<()> {
    let map = value
        .as_object()
        .ok_or_else(|| AppError::invalid_arg("asr must be a JSON object"))?;
    for (k, v) in map {
        match k.as_str() {
            "url" => {
                let s = expect_str(v, "asr.url")?.trim();
                if !s.is_empty()
                    && !s.starts_with("ws://")
                    && !s.starts_with("wss://")
                    && !s.starts_with("http://")
                    && !s.starts_with("https://")
                {
                    return Err(AppError::invalid_arg(
                        "asr.url must start with ws://, wss://, http://, or https://",
                    ));
                }
                target.url = s.to_string();
            }
            "userId" => {
                target.user_id = expect_str(v, "asr.userId")?.trim().to_string();
            }
            "token" => {
                target.token = expect_str(v, "asr.token")?.trim().to_string();
            }
            other => {
                return Err(AppError::invalid_arg(format!(
                    "Unknown asr setting field: {other}"
                )));
            }
        }
    }
    Ok(())
}

fn apply_llm_patch(target: &mut LlmConfig, value: &Value) -> AppResult<()> {
    let map = value
        .as_object()
        .ok_or_else(|| AppError::invalid_arg("llm must be a JSON object"))?;
    for (k, v) in map {
        match k.as_str() {
            "baseUrl" => {
                let s = expect_str(v, "llm.baseUrl")?.trim();
                if !s.is_empty() && !s.starts_with("http://") && !s.starts_with("https://") {
                    return Err(AppError::invalid_arg(
                        "llm.baseUrl must start with http:// or https://",
                    ));
                }
                target.base_url = s.to_string();
            }
            "apiKey" => {
                target.api_key = expect_str(v, "llm.apiKey")?.trim().to_string();
            }
            "polishModel" => {
                target.polish_model = expect_str(v, "llm.polishModel")?.trim().to_string();
            }
            "translateModel" => {
                target.translate_model = expect_str(v, "llm.translateModel")?.trim().to_string();
            }
            other => {
                return Err(AppError::invalid_arg(format!(
                    "Unknown llm setting field: {other}"
                )));
            }
        }
    }
    Ok(())
}

fn apply_finish_tip_patch(target: &mut FinishTipShown, value: &Value) -> AppResult<()> {
    let map = value
        .as_object()
        .ok_or_else(|| AppError::invalid_arg("finishTipShown must be a JSON object"))?;
    for (k, v) in map {
        match k.as_str() {
            "dictate" => target.dictate = expect_bool(v, "finishTipShown.dictate")?,
            "translate" => target.translate = expect_bool(v, "finishTipShown.translate")?,
            other => {
                return Err(AppError::invalid_arg(format!(
                    "Unknown finishTipShown field: {other}"
                )));
            }
        }
    }
    Ok(())
}

/* -------------------------------------------------------------------------- */
/* Hotkey validation & normalization                                          */
/* -------------------------------------------------------------------------- */

/// Validates and canonicalizes a `HotkeyConfig` according to `architecture.md` §6
/// and `ipc-contract.md` §4.
///
/// Error codes:
/// - `invalidHotkey`: empty/excess action bindings, empty binding, `Fn`, unknown key,
///   lone alphanumeric / non-trigger key, duplicate key within a single binding.
/// - `tooManyKeys`: a binding contains more than 3 keys.
/// - `reservedHotkey`: Windows system reserved keys or combos (`Escape`, lone
///   `Ctrl`/`Shift`/`Alt`/`LeftAlt`/`Win`, `Win+*`, `Ctrl+C/V/X/A/S/Z/Y`,
///   `Alt+Tab`, `Alt+F4`, `Ctrl+Alt+Delete`, etc.).
/// - `duplicateBinding`: identical normalized binding appears twice in the same action.
/// - `duplicateHotkey`: a binding is shared across `dictate` and `translate`.
pub fn validate_and_normalize_hotkeys(config: &HotkeyConfig) -> AppResult<HotkeyConfig> {
    let dictate = validate_action_bindings(&config.dictate, "dictate")?;
    let translate = validate_action_bindings(&config.translate, "translate")?;

    let dictate_set: HashSet<&HotkeyBinding> = dictate.iter().collect();
    for binding in &translate {
        if dictate_set.contains(binding) {
            return Err(AppError::duplicate_hotkey(format!(
                "Hotkey {:?} is already bound to another action",
                binding
            )));
        }
    }

    Ok(HotkeyConfig { dictate, translate })
}

fn validate_action_bindings(
    bindings: &[HotkeyBinding],
    action_name: &str,
) -> AppResult<Vec<HotkeyBinding>> {
    if bindings.len() < MIN_BINDINGS_PER_ACTION || bindings.len() > MAX_BINDINGS_PER_ACTION {
        return Err(AppError::invalid_hotkey(format!(
            "Action '{action_name}' must have between {MIN_BINDINGS_PER_ACTION} and {MAX_BINDINGS_PER_ACTION} hotkey bindings"
        )));
    }

    let mut normalized_list = Vec::with_capacity(bindings.len());
    let mut seen: HashSet<HotkeyBinding> = HashSet::with_capacity(bindings.len());

    for raw_binding in bindings {
        let normalized = validate_and_normalize_binding(raw_binding)?;
        if !seen.insert(normalized.clone()) {
            return Err(AppError::duplicate_binding(format!(
                "Duplicate hotkey binding {:?} within '{action_name}'",
                normalized
            )));
        }
        normalized_list.push(normalized);
    }

    Ok(normalized_list)
}

fn validate_and_normalize_binding(raw_binding: &[String]) -> AppResult<HotkeyBinding> {
    if raw_binding.is_empty() {
        return Err(AppError::invalid_hotkey("Hotkey binding cannot be empty"));
    }
    if raw_binding.len() > MAX_KEYS_PER_BINDING {
        return Err(AppError::too_many_keys(format!(
            "Hotkey binding cannot exceed {MAX_KEYS_PER_BINDING} keys"
        )));
    }

    let mut canonical: Vec<String> = Vec::with_capacity(raw_binding.len());
    let mut seen_keys: HashSet<String> = HashSet::with_capacity(raw_binding.len());

    for raw_key in raw_binding {
        let key = canonicalize_key(raw_key)?;
        if !seen_keys.insert(key.clone()) {
            return Err(AppError::invalid_hotkey(format!(
                "Duplicate key '{key}' within a single hotkey binding"
            )));
        }
        canonical.push(key);
    }

    canonical.sort_by(|a, b| {
        key_sort_rank(a)
            .cmp(&key_sort_rank(b))
            .then_with(|| a.cmp(b))
    });

    validate_binding_semantics(&canonical)?;
    Ok(canonical)
}

fn canonicalize_key(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::invalid_hotkey("Hotkey key name cannot be empty"));
    }

    if trimmed.eq_ignore_ascii_case("fn") {
        return Err(AppError::invalid_hotkey(
            "Fn key is not supported on Windows",
        ));
    }

    if trimmed.eq_ignore_ascii_case("escape") || trimmed.eq_ignore_ascii_case("esc") {
        return Err(AppError::reserved_hotkey(
            "Escape is reserved for cancelling dictation",
        ));
    }

    // Standard modifiers & aliases
    let mapped = match trimmed.to_ascii_lowercase().as_str() {
        "leftctrl" | "leftcontrol" | "lcontrol" | "lctrl" => "LeftCtrl",
        "rightctrl" | "rightcontrol" | "rcontrol" | "rctrl" => "RightCtrl",
        "ctrl" | "control" => "Ctrl",
        "leftalt" | "lalt" => "LeftAlt",
        "rightalt" | "ralt" => "RightAlt",
        "alt" => "Alt",
        "leftshift" | "lshift" => "LeftShift",
        "rightshift" | "rshift" => "RightShift",
        "shift" => "Shift",
        "leftwin" | "leftmeta" | "lwin" => "LeftWin",
        "rightwin" | "rightmeta" | "rwin" => "RightWin",
        "win" | "meta" | "super" => "Win",
        "mousemiddle" | "middlemouse" => "MouseMiddle",
        "mouseside1" | "mousex1" => "MouseSide1",
        "mouseside2" | "mousex2" => "MouseSide2",
        "space" => "Space",
        "tab" => "Tab",
        "capslock" => "CapsLock",
        "enter" | "return" => "Enter",
        "backspace" => "Backspace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "arrowup" | "up" => "ArrowUp",
        "arrowdown" | "down" => "ArrowDown",
        "arrowleft" | "left" => "ArrowLeft",
        "arrowright" | "right" => "ArrowRight",
        "printscreen" => "PrintScreen",
        "scrolllock" => "ScrollLock",
        "pause" => "Pause",
        "contextmenu" => "ContextMenu",
        "backquote" => "Backquote",
        "minus" => "Minus",
        "equal" => "Equal",
        "bracketleft" => "BracketLeft",
        "bracketright" => "BracketRight",
        "backslash" => "Backslash",
        "semicolon" => "Semicolon",
        "quote" => "Quote",
        "comma" => "Comma",
        "period" => "Period",
        "slash" => "Slash",
        "numpadadd" => "NumpadAdd",
        "numpadsubtract" => "NumpadSubtract",
        "numpadmultiply" => "NumpadMultiply",
        "numpaddivide" => "NumpadDivide",
        "numpaddecimal" => "NumpadDecimal",
        _ => {
            if let Some(canon) = canonicalize_alnum_or_fn_key(trimmed) {
                return Ok(canon);
            }
            return Err(AppError::invalid_hotkey(format!(
                "Unsupported hotkey key: {trimmed}"
            )));
        }
    };

    Ok(mapped.to_string())
}

fn canonicalize_alnum_or_fn_key(trimmed: &str) -> Option<String> {
    let bytes = trimmed.as_bytes();
    // Single ASCII letter A-Z -> KeyA..KeyZ
    if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() {
        return Some(format!("Key{}", (bytes[0] as char).to_ascii_uppercase()));
    }
    // Single ASCII digit 0-9 -> Digit0..Digit9
    if bytes.len() == 1 && bytes[0].is_ascii_digit() {
        return Some(format!("Digit{}", bytes[0] as char));
    }
    // KeyA..KeyZ
    if bytes.len() == 4
        && trimmed[..3].eq_ignore_ascii_case("key")
        && bytes[3].is_ascii_alphabetic()
    {
        return Some(format!("Key{}", (bytes[3] as char).to_ascii_uppercase()));
    }
    // Digit0..Digit9
    if bytes.len() == 6 && trimmed[..5].eq_ignore_ascii_case("digit") && bytes[5].is_ascii_digit() {
        return Some(format!("Digit{}", bytes[5] as char));
    }
    // Numpad0..Numpad9
    if bytes.len() == 7 && trimmed[..6].eq_ignore_ascii_case("numpad") && bytes[6].is_ascii_digit()
    {
        return Some(format!("Numpad{}", bytes[6] as char));
    }
    // F1..F24
    if (bytes.len() == 2 || bytes.len() == 3)
        && (bytes[0] == b'F' || bytes[0] == b'f')
        && trimmed[1..].bytes().all(|b| b.is_ascii_digit())
    {
        if let Ok(num) = trimmed[1..].parse::<u8>() {
            if (1..=24).contains(&num) {
                return Some(format!("F{num}"));
            }
        }
    }
    None
}

fn key_sort_rank(key: &str) -> u8 {
    match key {
        "Ctrl" | "LeftCtrl" | "RightCtrl" => 0,
        "Alt" | "LeftAlt" | "RightAlt" => 1,
        "Shift" | "LeftShift" | "RightShift" => 2,
        "Win" | "LeftWin" | "RightWin" => 3,
        "MouseMiddle" | "MouseSide1" | "MouseSide2" => 4,
        _ => 5,
    }
}

fn is_ctrl(key: &str) -> bool {
    matches!(key, "Ctrl" | "LeftCtrl" | "RightCtrl")
}

fn is_alt(key: &str) -> bool {
    matches!(key, "Alt" | "LeftAlt" | "RightAlt")
}

fn is_shift(key: &str) -> bool {
    matches!(key, "Shift" | "LeftShift" | "RightShift")
}

fn is_win(key: &str) -> bool {
    matches!(key, "Win" | "LeftWin" | "RightWin")
}

fn is_modifier(key: &str) -> bool {
    is_ctrl(key) || is_alt(key) || is_shift(key) || is_win(key)
}

fn is_mouse_button(key: &str) -> bool {
    matches!(key, "MouseMiddle" | "MouseSide1" | "MouseSide2")
}

fn is_function_key(key: &str) -> bool {
    key.starts_with('F') && key.len() >= 2 && key[1..].bytes().all(|b| b.is_ascii_digit())
}

fn validate_binding_semantics(keys: &[String]) -> AppResult<()> {
    // Any binding containing Win / LeftWin / RightWin is reserved by Windows
    if keys.iter().any(|k| is_win(k)) {
        return Err(AppError::reserved_hotkey(
            "Windows key combinations are reserved by the system",
        ));
    }

    if keys.len() == 1 {
        let k = keys[0].as_str();
        // Lone generic/left system modifiers reserved
        if matches!(k, "Ctrl" | "Shift" | "Alt" | "LeftAlt") {
            return Err(AppError::reserved_hotkey(format!(
                "Single key '{k}' is reserved by the system"
            )));
        }
        // Allowed standalone triggers: RightAlt, RightCtrl, RightShift, LeftCtrl, LeftShift,
        // mouse buttons, function keys F1..F24, and dedicated non-typing keys.
        let allowed_single = matches!(
            k,
            "RightAlt"
                | "RightCtrl"
                | "RightShift"
                | "LeftCtrl"
                | "LeftShift"
                | "MouseMiddle"
                | "MouseSide1"
                | "MouseSide2"
                | "CapsLock"
                | "Pause"
                | "ScrollLock"
                | "Insert"
                | "ContextMenu"
        ) || is_function_key(k);

        if !allowed_single {
            return Err(AppError::invalid_hotkey(format!(
                "Key '{k}' cannot be used alone; combine it with Ctrl, Alt, or Shift"
            )));
        }
        return Ok(());
    }

    // Multi-key bindings (2 or 3 keys): must contain at least one modifier or mouse button
    let has_modifier = keys.iter().any(|k| is_modifier(k));
    let has_mouse = keys.iter().any(|k| is_mouse_button(k));
    if !has_modifier && !has_mouse {
        return Err(AppError::invalid_hotkey(
            "Multi-key hotkey must include at least one modifier key (Ctrl, Alt, or Shift)",
        ));
    }

    // Check reserved system combos
    if is_reserved_combo(keys) {
        return Err(AppError::reserved_hotkey(format!(
            "Hotkey combination {:?} is reserved by Windows",
            keys
        )));
    }

    Ok(())
}

fn is_reserved_combo(keys: &[String]) -> bool {
    let has_ctrl = keys.iter().any(|k| is_ctrl(k));
    let has_alt = keys.iter().any(|k| is_alt(k));
    let has_shift = keys.iter().any(|k| is_shift(k));
    let non_mods: Vec<&str> = keys
        .iter()
        .map(String::as_str)
        .filter(|k| !is_modifier(k))
        .collect();

    // 2-key modifier-only reserved combos:
    // Generic Alt+Shift or LeftAlt+LeftShift switches keyboard layout on Windows.
    // Note: RightAlt+RightShift is explicitly ALLOWED as the default translation hotkey!
    if keys.len() == 2 && non_mods.is_empty() {
        if (keys[0] == "Alt" && keys[1] == "Shift")
            || (keys[0] == "LeftAlt" && keys[1] == "LeftShift")
        {
            return true;
        }
        return false;
    }

    if non_mods.len() != 1 {
        return false;
    }
    let main_key = non_mods[0];

    // Ctrl + <key> (without Alt or Shift)
    if has_ctrl && !has_alt && !has_shift {
        return matches!(
            main_key,
            "KeyC"
                | "KeyV"
                | "KeyX"
                | "KeyA"
                | "KeyS"
                | "KeyZ"
                | "KeyY"
                | "NumpadAdd"
                | "NumpadSubtract"
        );
    }

    // Alt + <key> (without Ctrl or Shift)
    if has_alt && !has_ctrl && !has_shift {
        return matches!(main_key, "Tab" | "F4" | "PrintScreen" | "Space");
    }

    // Ctrl + Shift + <key>
    if has_ctrl && has_shift && !has_alt {
        return matches!(main_key, "Tab" | "KeyN" | "KeyT" | "Delete" | "KeyR");
    }

    // Ctrl + Alt + <key>
    if has_ctrl && has_alt && !has_shift {
        return matches!(main_key, "Delete");
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    /// Runs `f` with a scoped subscriber installed on the current thread.
    ///
    /// `tracing` caches, per call site, the interest reported by the dispatcher that is current the
    /// first time that call site runs. This test binary installs no global default subscriber, so a
    /// call made outside a subscriber would cache "never" for the rest of the process, and
    /// `import_env_logs_only_field_names_never_values` would then miss events depending on test
    /// order. Every call that emits an event therefore goes through this helper.
    fn with_scoped_subscriber<T>(f: impl FnOnce() -> T) -> T {
        tracing::subscriber::with_default(tracing_subscriber::registry(), f)
    }

    #[test]
    fn defaults_match_ipc_contract() {
        let s = Settings::default();
        assert_eq!(s.theme, ThemeSetting::System);
        assert_eq!(s.ui_language, UiLanguage::Zh);
        assert!(s.polish_enabled);
        assert_eq!(s.target_language, "en");
        assert!(s.auto_paste);
        assert_eq!(s.punctuation_mode, PunctuationMode::Smart);
        assert!(!s.show_live_transcript);
        assert_eq!(s.result_display, ResultDisplayMode::Translation);
        assert!(s.launch_at_login);
        assert!(s.hidden_on_launch);
        assert!(!s.onboarding_completed);
        assert_eq!(s.input_device_id, None);
        assert_eq!(s.typing_baseline_cpm, 40);
        assert_eq!(s.history_retention, HistoryRetention::Forever);
        assert_eq!(s.hotkeys.dictate, vec![vec!["RightAlt".to_string()]]);
        assert_eq!(
            s.hotkeys.translate,
            vec![vec!["RightAlt".to_string(), "RightShift".to_string()]]
        );
    }

    #[test]
    fn env_fallbacks_only_fill_empty_stored_values() {
        let mut s = Settings::default();
        s.asr.url = "wss://stored.example.test/asr".to_string();
        s.llm.api_key = "stored-key".to_string();

        let env_map: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "wss://env.example.test/asr"),
            (ENV_ASR_USER_ID, "env-user"),
            (ENV_ASR_TOKEN, "env-token"),
            (ENV_LLM_BASE_URL, "https://llm.example.test/v1"),
            (ENV_LLM_API_KEY, "env-key"),
            (ENV_LLM_MODEL, "demo-model"),
        ]);

        s.apply_env_fallbacks_with(|k| env_map.get(k).map(|v| (*v).to_string()));

        // Stored non-empty values MUST win
        assert_eq!(s.asr.url, "wss://stored.example.test/asr");
        assert_eq!(s.llm.api_key, "stored-key");
        // Empty fields receive env fallbacks
        assert_eq!(s.asr.user_id, "env-user");
        assert_eq!(s.asr.token, "env-token");
        assert_eq!(s.llm.base_url, "https://llm.example.test/v1");
        assert_eq!(s.llm.polish_model, "demo-model");
        assert_eq!(s.llm.translate_model, "demo-model");
    }

    #[test]
    fn import_env_fills_empty_fields_and_persists_to_db() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let mut settings = db.load_settings().expect("load initial defaults");

        let env_map: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "  wss://asr.example.test/ws  "),
            (ENV_ASR_USER_ID, " fake-user-01 "),
            (ENV_ASR_TOKEN, " fake-asr-token-xyz "),
            (ENV_LLM_BASE_URL, " https://llm.example.test/v1 "),
            (ENV_LLM_API_KEY, " fake-llm-api-key-xyz "),
            (ENV_LLM_POLISH_MODEL, " fake-polish-model "),
            (ENV_LLM_TRANSLATE_MODEL, " fake-translate-model "),
        ]);

        let imported = with_scoped_subscriber(|| {
            settings.import_env_to_stored_with(
                |k| env_map.get(k).map(|v| (*v).to_string()),
                |next| db.save_settings(next),
            )
        });

        assert_eq!(
            imported,
            vec![
                "asr.url",
                "asr.userId",
                "asr.token",
                "llm.baseUrl",
                "llm.apiKey",
                "llm.polishModel",
                "llm.translateModel",
            ]
        );
        assert_eq!(settings.asr.url, "wss://asr.example.test/ws");
        assert_eq!(settings.asr.user_id, "fake-user-01");
        assert_eq!(settings.asr.token, "fake-asr-token-xyz");
        assert_eq!(settings.llm.base_url, "https://llm.example.test/v1");
        assert_eq!(settings.llm.api_key, "fake-llm-api-key-xyz");
        assert_eq!(settings.llm.polish_model, "fake-polish-model");
        assert_eq!(settings.llm.translate_model, "fake-translate-model");

        // Reloading from SQLite without environment variables still has all imported values
        let reloaded = db.load_settings().expect("reload persisted settings");
        assert_eq!(reloaded, settings);
    }

    #[test]
    fn import_env_does_not_overwrite_non_empty_stored_fields() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let mut stored = Settings::default();
        stored.asr.url = "wss://saved.example.test/ws".to_string();
        stored.asr.user_id = "saved-user".to_string();
        stored.llm.api_key = "saved-fake-key".to_string();
        stored.llm.polish_model = "saved-polish".to_string();
        db.save_settings(&stored).expect("seed stored settings");

        let mut loaded = db.load_settings().expect("load seeded settings");
        let env_map: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "wss://env.example.test/ws"),
            (ENV_ASR_USER_ID, "env-user"),
            (ENV_ASR_TOKEN, "env-fake-token"),
            (ENV_LLM_BASE_URL, "https://env-llm.example.test/v1"),
            (ENV_LLM_API_KEY, "env-fake-key"),
            (ENV_LLM_MODEL, "env-shared-model"),
        ]);

        let imported = with_scoped_subscriber(|| {
            loaded.import_env_to_stored_with(
                |k| env_map.get(k).map(|v| (*v).to_string()),
                |next| db.save_settings(next),
            )
        });

        assert_eq!(
            imported,
            vec!["asr.token", "llm.baseUrl", "llm.translateModel"]
        );
        // Existing saved values must not be overwritten
        assert_eq!(loaded.asr.url, "wss://saved.example.test/ws");
        assert_eq!(loaded.asr.user_id, "saved-user");
        assert_eq!(loaded.llm.api_key, "saved-fake-key");
        assert_eq!(loaded.llm.polish_model, "saved-polish");
        // Previously empty fields are filled and persisted
        assert_eq!(loaded.asr.token, "env-fake-token");
        assert_eq!(loaded.llm.base_url, "https://env-llm.example.test/v1");
        assert_eq!(loaded.llm.translate_model, "env-shared-model");

        let reloaded = db.load_settings().expect("reload merged settings");
        assert_eq!(reloaded, loaded);
    }

    #[test]
    fn import_env_does_not_write_when_no_env_or_nothing_to_import() {
        // Case 1: no environment variables set
        let mut settings = Settings::default();
        let mut save_calls = 0usize;
        let imported = settings.import_env_to_stored_with(
            |_| None,
            |_| {
                save_calls += 1;
                Ok(())
            },
        );
        assert!(imported.is_empty());
        assert_eq!(save_calls, 0);

        // Case 2: only empty / whitespace environment variables
        let blank_env: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "   "),
            (ENV_ASR_USER_ID, ""),
            (ENV_ASR_USERID_LEGACY, "\t\n"),
            (ENV_ASR_TOKEN, " "),
            (ENV_LLM_BASE_URL, ""),
            (ENV_LLM_API_KEY, "  "),
            (ENV_LLM_MODEL, " "),
            (ENV_LLM_POLISH_MODEL, ""),
            (ENV_LLM_TRANSLATE_MODEL, ""),
        ]);
        let imported = settings.import_env_to_stored_with(
            |k| blank_env.get(k).map(|v| (*v).to_string()),
            |_| {
                save_calls += 1;
                Ok(())
            },
        );
        assert!(imported.is_empty());
        assert_eq!(save_calls, 0);

        // Case 3: all fields already populated in stored settings
        let mut complete = Settings::default();
        complete.asr.url = "wss://saved.example.test/ws".to_string();
        complete.asr.user_id = "saved-user".to_string();
        complete.asr.token = "saved-fake-token".to_string();
        complete.llm.base_url = "https://saved.example.test/v1".to_string();
        complete.llm.api_key = "saved-fake-key".to_string();
        complete.llm.polish_model = "saved-polish".to_string();
        complete.llm.translate_model = "saved-translate".to_string();

        let populated_env: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "wss://env.example.test/ws"),
            (ENV_ASR_USER_ID, "env-user"),
            (ENV_ASR_TOKEN, "env-fake-token"),
            (ENV_LLM_BASE_URL, "https://env.example.test/v1"),
            (ENV_LLM_API_KEY, "env-fake-key"),
            (ENV_LLM_POLISH_MODEL, "env-polish"),
            (ENV_LLM_TRANSLATE_MODEL, "env-translate"),
        ]);
        let imported = complete.import_env_to_stored_with(
            |k| populated_env.get(k).map(|v| (*v).to_string()),
            |_| {
                save_calls += 1;
                Ok(())
            },
        );
        assert!(imported.is_empty());
        assert_eq!(save_calls, 0);
    }

    #[test]
    fn import_env_respects_each_field_rule_and_fallback_precedence() {
        // Legacy VOICEDICTATION_ASR_USERID used when VOICEDICTATION_ASR_USER_ID is absent or blank,
        // and VOICEDICTATION_LLM_MODEL populates both polishModel and translateModel when specific vars are absent.
        let mut s1 = Settings::default();
        s1.asr.url = "   ".to_string(); // whitespace-only stored value counts as empty
        let env1: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_URL, "wss://legacy.example.test/ws"),
            (ENV_ASR_USER_ID, "   "),
            (ENV_ASR_USERID_LEGACY, "legacy-user"),
            (ENV_ASR_TOKEN, "fake-token-1"),
            (ENV_LLM_BASE_URL, "https://llm.example.test/v1"),
            (ENV_LLM_API_KEY, "fake-key-1"),
            (ENV_LLM_POLISH_MODEL, "  "),
            (ENV_LLM_TRANSLATE_MODEL, ""),
            (ENV_LLM_MODEL, "shared-model"),
        ]);
        let imported1 = with_scoped_subscriber(|| {
            s1.import_env_to_stored_with(|k| env1.get(k).map(|v| (*v).to_string()), |_| Ok(()))
        });
        assert_eq!(imported1.len(), 7);
        assert_eq!(s1.asr.url, "wss://legacy.example.test/ws");
        assert_eq!(s1.asr.user_id, "legacy-user");
        assert_eq!(s1.asr.token, "fake-token-1");
        assert_eq!(s1.llm.base_url, "https://llm.example.test/v1");
        assert_eq!(s1.llm.api_key, "fake-key-1");
        assert_eq!(s1.llm.polish_model, "shared-model");
        assert_eq!(s1.llm.translate_model, "shared-model");

        // Primary VOICEDICTATION_ASR_USER_ID wins over legacy VOICEDICTATION_ASR_USERID;
        // specific polish model wins over VOICEDICTATION_LLM_MODEL while translate model still falls back to it.
        let mut s2 = Settings::default();
        let env2: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_USER_ID, "primary-user"),
            (ENV_ASR_USERID_LEGACY, "legacy-user"),
            (ENV_LLM_POLISH_MODEL, "dedicated-polish"),
            (ENV_LLM_MODEL, "fallback-model"),
        ]);
        let imported2 = with_scoped_subscriber(|| {
            s2.import_env_to_stored_with(|k| env2.get(k).map(|v| (*v).to_string()), |_| Ok(()))
        });
        assert_eq!(
            imported2,
            vec!["asr.userId", "llm.polishModel", "llm.translateModel"]
        );
        assert_eq!(s2.asr.user_id, "primary-user");
        assert_eq!(s2.llm.polish_model, "dedicated-polish");
        assert_eq!(s2.llm.translate_model, "fallback-model");

        // Specific translate model wins over VOICEDICTATION_LLM_MODEL while polish model falls back to it.
        let mut s3 = Settings::default();
        let env3: HashMap<&str, &str> = HashMap::from([
            (ENV_LLM_TRANSLATE_MODEL, "dedicated-translate"),
            (ENV_LLM_MODEL, "fallback-model"),
        ]);
        let imported3 = with_scoped_subscriber(|| {
            s3.import_env_to_stored_with(|k| env3.get(k).map(|v| (*v).to_string()), |_| Ok(()))
        });
        assert_eq!(imported3, vec!["llm.polishModel", "llm.translateModel"]);
        assert_eq!(s3.llm.polish_model, "fallback-model");
        assert_eq!(s3.llm.translate_model, "dedicated-translate");
    }

    #[test]
    fn import_env_save_failure_keeps_stored_unchanged_and_preserves_fallback() {
        let mut stored = Settings::default();
        stored.asr.url = "wss://saved.example.test/ws".to_string();

        let env_map: HashMap<&str, &str> = HashMap::from([
            (ENV_ASR_TOKEN, "fake-secret-token"),
            (ENV_LLM_API_KEY, "fake-secret-key"),
        ]);

        let imported = with_scoped_subscriber(|| {
            stored.import_env_to_stored_with(
                |k| env_map.get(k).map(|v| (*v).to_string()),
                |_| Err(AppError::io("simulated read-only data directory")),
            )
        });

        assert!(imported.is_empty());
        // Stored settings remain untouched when persistence fails
        assert_eq!(stored.asr.url, "wss://saved.example.test/ws");
        assert!(stored.asr.token.is_empty());
        assert!(stored.llm.api_key.is_empty());

        // Existing in-memory fallback path still works afterwards
        let mut effective = stored.clone();
        effective.apply_env_fallbacks_with(|k| env_map.get(k).map(|v| (*v).to_string()));
        assert_eq!(effective.asr.token, "fake-secret-token");
        assert_eq!(effective.llm.api_key, "fake-secret-key");
    }

    #[test]
    fn import_env_logs_only_field_names_never_values() {
        use std::sync::{Arc, Mutex};
        use tracing::field::{Field, Visit};
        use tracing::{Event, Level, Subscriber};
        use tracing_subscriber::layer::{Context, SubscriberExt};
        use tracing_subscriber::Layer;

        #[derive(Clone, Default)]
        struct RecordedEvents(Arc<Mutex<Vec<(Level, String)>>>);

        struct EventRecorder {
            records: RecordedEvents,
        }

        #[derive(Default)]
        struct RawVisitor(Vec<String>);

        impl Visit for RawVisitor {
            fn record_str(&mut self, field: &Field, value: &str) {
                self.0.push(format!("{}={}", field.name(), value));
            }
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                self.0.push(format!("{}={:?}", field.name(), value));
            }
        }

        impl<S: Subscriber> Layer<S> for EventRecorder {
            fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
                let mut visitor = RawVisitor::default();
                event.record(&mut visitor);
                self.records
                    .0
                    .lock()
                    .unwrap()
                    .push((*event.metadata().level(), visitor.0.join(" ")));
            }
        }

        let records = RecordedEvents::default();
        let subscriber = tracing_subscriber::registry().with(EventRecorder {
            records: records.clone(),
        });

        let secret_token = "fake-do-not-log-asr-token-999";
        let secret_key = "fake-do-not-log-llm-key-888";
        let env_map: HashMap<&str, &str> =
            HashMap::from([(ENV_ASR_TOKEN, secret_token), (ENV_LLM_API_KEY, secret_key)]);

        tracing::subscriber::with_default(subscriber, || {
            let mut ok_settings = Settings::default();
            let _ = ok_settings.import_env_to_stored_with(
                |k| env_map.get(k).map(|v| (*v).to_string()),
                |_| Ok(()),
            );

            let mut fail_settings = Settings::default();
            let _ = fail_settings.import_env_to_stored_with(
                |k| env_map.get(k).map(|v| (*v).to_string()),
                |_| Err(AppError::io("simulated write failure")),
            );
        });

        let logged = records.0.lock().unwrap();
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[0].0, Level::INFO);
        assert!(logged[0].1.contains("asr.token"));
        assert!(logged[0].1.contains("llm.apiKey"));
        assert!(!logged[0].1.contains(secret_token));
        assert!(!logged[0].1.contains(secret_key));

        assert_eq!(logged[1].0, Level::WARN);
        assert!(logged[1].1.contains("asr.token"));
        assert!(logged[1].1.contains("llm.apiKey"));
        assert!(!logged[1].1.contains(secret_token));
        assert!(!logged[1].1.contains(secret_key));
    }

    #[test]
    fn update_settings_rejects_hotkeys_and_invalid_values_atomically() {
        let mut s = Settings::default();
        let err = s
            .apply_patch(&json!({
                "theme": "dark",
                "hotkeys": { "dictate": [["RightCtrl"]], "translate": [["RightAlt", "RightShift"]] }
            }))
            .expect_err("hotkeys must be rejected");
        assert_eq!(err.code, "invalidArgument");
        // Must remain unchanged on error
        assert_eq!(s.theme, ThemeSetting::System);

        // Out-of-range typingBaselineCpm
        let err = s
            .apply_patch(&json!({ "typingBaselineCpm": 0 }))
            .expect_err("zero cpm rejected");
        assert_eq!(err.code, "invalidArgument");

        // Valid partial patch updates fields cleanly including nullable inputDeviceId
        s.apply_patch(&json!({
            "theme": "dark",
            "uiLanguage": "en",
            "inputDeviceId": "mic-1",
            "typingBaselineCpm": 60,
            "asr": { "url": "wss://asr.example.test/ws" }
        }))
        .expect("valid patch");
        assert_eq!(s.theme, ThemeSetting::Dark);
        assert_eq!(s.ui_language, UiLanguage::En);
        assert_eq!(s.input_device_id.as_deref(), Some("mic-1"));
        assert_eq!(s.typing_baseline_cpm, 60);
        assert_eq!(s.asr.url, "wss://asr.example.test/ws");

        // Explicit null clears inputDeviceId
        s.apply_patch(&json!({ "inputDeviceId": null }))
            .expect("null clears device id");
        assert_eq!(s.input_device_id, None);
    }

    #[test]
    fn hotkey_validation_accepts_valid_bindings_and_normalizes_order() {
        let cfg = HotkeyConfig {
            dictate: vec![
                vec!["RightAlt".into()],
                vec!["MouseMiddle".into()],
                vec!["MouseSide1".into()],
            ],
            translate: vec![
                vec!["RightShift".into(), "RightAlt".into()],
                vec!["KeyK".into(), "LeftCtrl".into(), "LeftAlt".into()],
            ],
        };
        let norm = validate_and_normalize_hotkeys(&cfg).expect("valid config");
        assert_eq!(
            norm.translate[0],
            vec!["RightAlt".to_string(), "RightShift".to_string()]
        );
        assert_eq!(
            norm.translate[1],
            vec![
                "LeftCtrl".to_string(),
                "LeftAlt".to_string(),
                "KeyK".to_string()
            ]
        );
    }

    #[test]
    fn hotkey_validation_rejects_all_forbidden_cases() {
        let valid_translate = vec![vec!["RightAlt".to_string(), "RightShift".to_string()]];

        // Lone alphanumeric
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![vec!["KeyA".into()]],
            translate: valid_translate.clone(),
        })
        .unwrap_err();
        assert_eq!(err.code, "invalidHotkey");

        // Fn key
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![vec!["Fn".into()]],
            translate: valid_translate.clone(),
        })
        .unwrap_err();
        assert_eq!(err.code, "invalidHotkey");

        // Reserved system combos & lone modifiers
        for reserved in [
            vec!["Ctrl", "KeyC"],
            vec!["LeftCtrl", "KeyC"],
            vec!["Alt", "Tab"],
            vec!["LeftAlt", "F4"],
            vec!["Win", "KeyR"],
            vec!["LeftWin", "KeyR"],
            vec!["LeftAlt"],
            vec!["Ctrl"],
            vec!["Shift"],
            vec!["Ctrl", "Alt", "Delete"],
        ] {
            let err = validate_and_normalize_hotkeys(&HotkeyConfig {
                dictate: vec![reserved.iter().map(|s| s.to_string()).collect()],
                translate: valid_translate.clone(),
            })
            .expect_err(&format!("expected reserved error for {reserved:?}"));
            assert_eq!(err.code, "reservedHotkey", "failed for {reserved:?}");
        }

        // >3 keys
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![vec![
                "LeftCtrl".into(),
                "LeftAlt".into(),
                "LeftShift".into(),
                "KeyA".into(),
            ]],
            translate: valid_translate.clone(),
        })
        .unwrap_err();
        assert_eq!(err.code, "tooManyKeys");

        // Duplicate binding within same action (even in reversed order)
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![
                vec!["LeftCtrl".into(), "KeyM".into()],
                vec!["KeyM".into(), "LeftCtrl".into()],
            ],
            translate: valid_translate.clone(),
        })
        .unwrap_err();
        assert_eq!(err.code, "duplicateBinding");

        // Duplicate across actions
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![vec!["RightAlt".into(), "RightShift".into()]],
            translate: vec![vec!["RightShift".into(), "RightAlt".into()]],
        })
        .unwrap_err();
        assert_eq!(err.code, "duplicateHotkey");

        // Empty action bindings list
        let err = validate_and_normalize_hotkeys(&HotkeyConfig {
            dictate: vec![],
            translate: valid_translate,
        })
        .unwrap_err();
        assert_eq!(err.code, "invalidHotkey");
    }
}

use serde::{Deserialize, Serialize};

/* -------------------------------------------------------------------------- */
/* Event name constants (docs/design/ipc-contract.md §5)                      */
/* -------------------------------------------------------------------------- */

pub const EVENT_SETTINGS_CHANGED: &str = "settings:changed";
pub const EVENT_DICTATION_STATE: &str = "dictation:state";
pub const EVENT_HOTKEY_CAPTURED: &str = "hotkey:captured";
pub const EVENT_MIC_TEST_UPDATE: &str = "mic-test:update";
pub const EVENT_TOAST_NOTICE_SHOW: &str = "toast-notice:show";
pub const EVENT_LANGUAGE_PICKER_OPEN: &str = "language-picker:open";
pub const EVENT_APP_NAVIGATE: &str = "app:navigate";
pub const EVENT_SETTINGS_SELECT_TAB: &str = "settings:select-tab";

/* -------------------------------------------------------------------------- */
/* Base domain types (docs/design/ipc-contract.md §2)                         */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Dictate,
    Translate,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dictate => "dictate",
            Self::Translate => "translate",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "dictate" => Some(Self::Dictate),
            "translate" => Some(Self::Translate),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModeFilter {
    All,
    Dictate,
    Translate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MainPage {
    Home,
    History,
    Usage,
    Dictionary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsTab {
    General,
    Shortcuts,
    Permissions,
    Services,
    Diagnostics,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

pub type HotkeyKey = String;
pub type HotkeyBinding = Vec<HotkeyKey>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub dictate: Vec<HotkeyBinding>,
    pub translate: Vec<HotkeyBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryStatus {
    Success,
    Failed,
}

impl HistoryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub created_at: i64,
    pub mode: Mode,
    pub source_text: String,
    pub result_text: String,
    pub target_language: Option<String>,
    pub context_text: Option<String>,
    pub app_name: Option<String>,
    pub duration_ms: i64,
    pub char_count: i64,
    pub polish_applied: bool,
    pub status: HistoryStatus,
    pub failure_code: Option<String>,
    pub failure_retryable: bool,
    pub has_audio: bool,
    pub audio_save_failed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDetail {
    #[serde(flatten)]
    pub item: HistoryItem,
    pub audio_path: Option<String>,
}

/// Internal DB insertion input for a completed or failed dictation/translation record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewHistoryRecord {
    pub id: String,
    pub created_at: i64,
    pub mode: Mode,
    pub source_text: String,
    pub result_text: String,
    pub target_language: Option<String>,
    pub context_text: Option<String>,
    pub app_name: Option<String>,
    pub duration_ms: i64,
    pub char_count: i64,
    pub polish_applied: bool,
    pub status: HistoryStatus,
    pub failure_code: Option<String>,
    pub failure_retryable: bool,
    pub audio_file: Option<String>,
    pub audio_save_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotWordSource {
    Manual,
    Import,
    Auto,
}

impl HotWordSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Import => "import",
            Self::Auto => "auto",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "import" => Some(Self::Import),
            "auto" => Some(Self::Auto),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotWordSourceFilter {
    All,
    Manual,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotWord {
    pub id: String,
    pub word: String,
    pub source: HotWordSource,
    pub created_at: i64,
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotWordImportFailure {
    pub line: usize,
    pub word: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotWordImportResult {
    pub total: usize,
    pub added: usize,
    pub duplicated: usize,
    pub failed: Vec<HotWordImportFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// Native sample rate of the input stream (`None` when it cannot be queried).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// Native channel count of the input stream (`None` when it cannot be queried).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageByMode {
    pub dictate: i64,
    pub translate: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDay {
    pub date: String,
    pub chars: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWeek {
    pub asr_chars: i64,
    pub by_mode: UsageByMode,
    pub days: Vec<UsageDay>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    pub speech_duration_ms: i64,
    pub speed_improvement_percent: f64,
    pub completed_count: i64,
    pub time_saved_ms: i64,
    pub asr_chars: i64,
    pub average_speed_cpm: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStreaks {
    pub current_days: i64,
    pub longest_days: i64,
    pub active_days: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageOverview {
    pub week: UsageWeek,
    pub totals: UsageTotals,
    pub streaks: UsageStreaks,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeatmapDay {
    pub date: String,
    pub level: u8,
    pub chars: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub time: i64,
    pub level: LogLevel,
    pub target: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDiagnostics {
    pub last_connect_ms: Option<i64>,
    pub first_interim_ms: Option<i64>,
    pub reconnect_count: u32,
    pub pending_audio_bytes: usize,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub code: String,
    pub message: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub data_dir: String,
    pub log_dir: String,
}

/* -------------------------------------------------------------------------- */
/* Settings types                                                             */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeSetting {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UiLanguage {
    Zh,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PunctuationMode {
    Smart,
    NoTrailingPeriod,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResultDisplayMode {
    None,
    Dictation,
    Translation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HistoryRetention {
    #[serde(rename = "forever")]
    Forever,
    #[serde(rename = "1")]
    Days1,
    #[serde(rename = "7")]
    Days7,
    #[serde(rename = "30")]
    Days30,
    #[serde(rename = "never")]
    Never,
}

impl HistoryRetention {
    /// Returns retention duration in milliseconds for bounded options, or `None` for
    /// `Forever` and `Never`.
    pub fn duration_ms(self) -> Option<i64> {
        const DAY_MS: i64 = 24 * 60 * 60 * 1000;
        match self {
            Self::Days1 => Some(DAY_MS),
            Self::Days7 => Some(7 * DAY_MS),
            Self::Days30 => Some(30 * DAY_MS),
            Self::Forever | Self::Never => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsrConfig {
    pub url: String,
    pub user_id: String,
    pub token: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmConfig {
    pub base_url: String,
    pub api_key: String,
    pub polish_model: String,
    pub translate_model: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishTipShown {
    pub dictate: bool,
    pub translate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeSetting,
    pub ui_language: UiLanguage,
    pub polish_enabled: bool,
    pub target_language: String,
    pub auto_paste: bool,
    pub punctuation_mode: PunctuationMode,
    pub show_live_transcript: bool,
    pub result_display: ResultDisplayMode,
    pub launch_at_login: bool,
    pub hidden_on_launch: bool,
    pub onboarding_completed: bool,
    pub input_device_id: Option<String>,
    pub interaction_sounds: bool,
    pub mute_other_audio: bool,
    pub terminal_paste_workaround: bool,
    pub auto_learn_hot_words: bool,
    pub typing_hint_enabled: bool,
    pub typing_baseline_cpm: u32,
    pub history_retention: HistoryRetention,
    pub hotkeys: HotkeyConfig,
    pub asr: AsrConfig,
    pub llm: LlmConfig,
    pub finish_tip_shown: FinishTipShown,
}

/* -------------------------------------------------------------------------- */
/* Dictation state snapshot (docs/design/ipc-contract.md §3)                  */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationPhase {
    Idle,
    Connecting,
    Recording,
    Reconnecting,
    Processing,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteStatus {
    Pasted,
    CopiedOnly,
    NotInserted,
    ClipboardChanged,
    BlockedElevated,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FeedbackLevel {
    Info,
    Warning,
    Error,
    ActionRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationResultKind {
    Dictation,
    Translation,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationHints {
    pub quiet_voice: bool,
    pub network_unstable: bool,
    pub upload_slow: bool,
    pub finish_tip: bool,
    pub shortcut_tip: bool,
    pub duration_warning: bool,
    pub reconnecting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationResult {
    pub kind: DictationResultKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteResult {
    pub status: PasteStatus,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackNotice {
    pub code: String,
    pub level: FeedbackLevel,
    pub auto_hide_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationState {
    pub session_id: Option<String>,
    pub mode: Mode,
    pub phase: DictationPhase,
    pub level: f32,
    pub voice_active: bool,
    pub started_at: Option<i64>,
    pub transcript: String,
    pub translate_preview: String,
    pub result: Option<DictationResult>,
    pub paste: Option<PasteResult>,
    pub feedback: Option<FeedbackNotice>,
    pub hints: DictationHints,
}

impl DictationState {
    pub fn idle() -> Self {
        Self {
            session_id: None,
            mode: Mode::Dictate,
            phase: DictationPhase::Idle,
            level: 0.0,
            voice_active: false,
            started_at: None,
            transcript: String::new(),
            translate_preview: String::new(),
            result: None,
            paste: None,
            feedback: None,
            hints: DictationHints::default(),
        }
    }
}

impl Default for DictationState {
    fn default() -> Self {
        Self::idle()
    }
}

/* -------------------------------------------------------------------------- */
/* Command request & response structs (docs/design/ipc-contract.md §4)        */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnchorPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathResult {
    pub path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowMainWindowReq {
    pub page: MainPage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenSettingsReq {
    pub tab: SettingsTab,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenExternalUrlReq {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPathReq {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetOnboardingActiveReq {
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadMicTestAudioReq {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicTestAudio {
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DictationSource {
    Hotkey,
    Card,
    Onboarding,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartDictationReq {
    pub mode: Mode,
    #[serde(default)]
    pub context: Option<String>,
    pub source: DictationSource,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryDictationReq {
    pub history_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetRecorderPassthroughReq {
    pub passthrough: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResizeRecorderReq {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenLanguagePickerReq {
    pub anchor: Option<AnchorPoint>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectTargetLanguageReq {
    pub code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToastNoticeKind {
    TypingHint,
    HotWord,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DismissToastNoticeReq {
    pub kind: ToastNoticeKind,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoHotWordReq {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsReq {
    pub patch: serde_json::Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHotkeysReq {
    pub hotkeys: HotkeyConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetHistoryRetentionReq {
    pub value: HistoryRetention,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartMicTestReq {
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListHistoryReq {
    pub mode: ModeFilter,
    #[serde(default)]
    pub query: String,
    pub cursor: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetHistoryReq {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteHistoryReq {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearHistoryReq {
    pub mode: ModeFilter,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportHistoryDocxReq {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveHistoryAudioReq {
    pub id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListHotWordsReq {
    pub source: HotWordSourceFilter,
    #[serde(default)]
    pub query: String,
    pub cursor: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddHotWordsReq {
    pub words: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHotWordReq {
    pub id: String,
    pub word: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteHotWordsReq {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportHotWordsFileReq {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetUsageOverviewReq {
    pub mode: ModeFilter,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetUsageHeatmapReq {
    pub month: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListLogsReq {
    pub limit: usize,
}

/* -------------------------------------------------------------------------- */
/* Event payloads (docs/design/ipc-contract.md §5)                            */
/* -------------------------------------------------------------------------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyCapturedPayload {
    pub keys: Vec<HotkeyKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MicTestState {
    Recording,
    Done,
    NoSignal,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicTestUpdatePayload {
    pub state: MicTestState,
    pub level: f32,
    pub elapsed_ms: u64,
    pub has_voice: bool,
    pub audio_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotWordToastItem {
    pub id: String,
    pub word: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToastNoticeShowPayload {
    #[serde(rename_all = "camelCase")]
    TypingHint { hotkey: String, dismissible: bool },
    #[serde(rename_all = "camelCase")]
    HotWord {
        words: Vec<HotWordToastItem>,
        duration_ms: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguagePickerOpenPayload {
    pub anchor: Option<AnchorPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppNavigatePayload {
    pub page: MainPage,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSelectTabPayload {
    pub tab: SettingsTab,
}

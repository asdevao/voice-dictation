# 前后端调用约定（IPC Contract）v1.5

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.4（2026-12-13，通知类型新增 `defaultMicChanged`；v1.3 于 2026-12-13 新增 `hide_main_window`、`set_onboarding_active`、`read_mic_test_audio`）。v1.5（2026-12-13 07:16，撤销 v1.4 的 `defaultMicChanged` 通知条类型：需求 R44 是 Windows 系统通知，改为 Rust 直接发出，新增命令 `preview_microphone_switch_notification`）。v1.6（2026-12-13 08:30：`preview_microphone_switch_notification` 已由 Rust 实现，无参数，返回 `Promise<void>`）。v1.7（2026-12-16：`set_onboarding_active` 的生效条件补充为“标志为真并且主窗口可见”，接口形状不变） |
| 状态 | 生效；改动必须同时改 Rust 命令与 `src/types/ipc.ts`，并更新本文件版本号 |
| 适用 | 前端 `src/bridge/`、Rust `src-tauri/src/commands/`、浏览器模拟层 `src/bridge/mock/` |

本文件是前端与 Rust 之间唯一的接口依据。前端不直接调用除窗口尺寸、位置以外的 Tauri 底层接口，一律经过 `src/bridge/index.ts` 暴露的函数。

## 1. 通用约定

- 命令名用小写蛇形（`list_history`），参数是一个对象（字段统一小驼峰 camelCase，与第 2–5 节接口定义一致；Rust 侧使用 `#[serde(rename_all = "camelCase")]`），例如 `invoke('list_history', { req })`。Tauri v2 默认把 Rust 参数名的蛇形改为驼峰传给前端，所以每个命令只设一个名为 `req` 的参数，避免命名转换问题。
- 事件名用「域名:动作」（`dictation:state`）。
- 时间戳一律 Unix 毫秒；时长一律毫秒；日期字符串 `YYYY-MM-DD`（本地时区）。
- 命令出错统一返回 `{ code: string, message: string }`：`code` 是稳定的错误码（前端据此查双语文案），`message` 是英文调试信息（只写日志与诊断页）。
- 所有用户可见文字由前端按错误码或状态码查文案，Rust 不向界面传现成的句子。例外：托盘菜单与 Windows 系统通知由 Rust 生成，文案放在 `src-tauri/src/i18n.rs`。

## 2. 基础类型

```ts
type Mode = 'dictate' | 'translate';
type MainPage = 'home' | 'history' | 'usage' | 'dictionary';
type SettingsTab = 'general' | 'shortcuts' | 'permissions' | 'services' | 'diagnostics' | 'about';
type LogLevel = 'trace' | 'debug' | 'info' | 'warn' | 'error';

/** 键名：LeftCtrl RightCtrl Ctrl LeftAlt RightAlt Alt LeftShift RightShift Shift Win
 *  LeftWin RightWin KeyA..KeyZ Digit0..Digit9 F1..F24 Space Tab CapsLock 以及其余虚拟键名；
 *  MouseMiddle MouseSide1 MouseSide2 */
type HotkeyKey = string;
type HotkeyBinding = HotkeyKey[];            // 1～3 个键
interface HotkeyConfig { dictate: HotkeyBinding[]; translate: HotkeyBinding[] }   // 各 1～3 组

interface Page<T> { items: T[]; nextCursor: string | null }

interface HistoryItem {
  id: string; createdAt: number; mode: Mode;
  sourceText: string;            // 识别原文
  resultText: string;            // 润色后文本或译文
  targetLanguage: string | null; contextText: string | null; appName: string | null;
  durationMs: number; charCount: number; polishApplied: boolean;
  status: 'success' | 'failed'; failureCode: string | null; failureRetryable: boolean;
  hasAudio: boolean; audioSaveFailed: boolean;
}
interface HistoryDetail extends HistoryItem { audioPath: string | null }

interface HotWord { id: string; word: string; source: 'manual' | 'import' | 'auto'; createdAt: number; editable: boolean }
interface HotWordImportFailure { line: number; word: string; reason: string }
interface HotWordImportResult { total: number; added: number; duplicated: number; failed: HotWordImportFailure[] }

interface InputDevice { id: string; name: string; isDefault: boolean }

interface UsageOverview {
  week: { asrChars: number; byMode: { dictate: number; translate: number }; days: { date: string; chars: number }[] };
  totals: { speechDurationMs: number; speedImprovementPercent: number; completedCount: number;
            timeSavedMs: number; asrChars: number; averageSpeedCpm: number };
  streaks: { currentDays: number; longestDays: number; activeDays: number };
}
interface HeatmapDay { date: string; level: 0 | 1 | 2 | 3; chars: number }

interface LogEntry { time: number; level: LogLevel; target: string; message: string }
interface ConnectionDiagnostics {
  lastConnectMs: number | null; firstInterimMs: number | null; reconnectCount: number;
  pendingAudioBytes: number; lastError: string | null;
}
interface TestResult { ok: boolean; code: string; message: string; elapsedMs: number }
interface AppInfo { name: string; version: string; dataDir: string; logDir: string }

interface Settings {
  theme: 'system' | 'light' | 'dark';
  uiLanguage: 'zh' | 'en';
  polishEnabled: boolean;
  targetLanguage: string;                 // 语种代码，默认 'en'
  autoPaste: boolean;
  punctuationMode: 'smart' | 'noTrailingPeriod';
  showLiveTranscript: boolean;
  resultDisplay: 'none' | 'dictation' | 'translation';
  launchAtLogin: boolean;
  hiddenOnLaunch: boolean;
  onboardingCompleted: boolean;
  inputDeviceId: string | null;           // null = 系统默认
  interactionSounds: boolean;
  muteOtherAudio: boolean;
  terminalPasteWorkaround: boolean;
  autoLearnHotWords: boolean;
  typingHintEnabled: boolean;
  typingBaselineCpm: number;              // 默认 40
  historyRetention: 'forever' | '1' | '7' | '30' | 'never';
  hotkeys: HotkeyConfig;
  asr: { url: string; userId: string; token: string };
  llm: { baseUrl: string; apiKey: string; polishModel: string; translateModel: string };
  finishTipShown: { dictate: boolean; translate: boolean };
}
```

## 3. 听写状态（一次录音的完整快照）

Rust 每次状态变化都推送完整快照；音量变化时最高每秒 20 次。前端只按快照渲染，窗口重新加载时用 `get_dictation_state` 取当前快照。

```ts
type DictationPhase = 'idle' | 'connecting' | 'recording' | 'reconnecting' | 'processing' | 'done' | 'failed' | 'cancelled';
type PasteStatus = 'pasted' | 'copiedOnly' | 'notInserted' | 'clipboardChanged' | 'blockedElevated' | 'skipped' | 'failed';

interface DictationHints {
  quietVoice: boolean; networkUnstable: boolean; uploadSlow: boolean;
  finishTip: boolean;                     // “再按 <快捷键> 结束…”首次提示
  shortcutTip: boolean;                   // “可以试试直接按 <快捷键> …”
  durationWarning: boolean;               // 进入最后 60 秒
  reconnecting: boolean;
}

interface DictationState {
  sessionId: string | null;
  mode: Mode;
  phase: DictationPhase;
  level: number;                          // 0～1，平滑后的音量
  voiceActive: boolean;                   // level > 0.08
  startedAt: number | null;
  transcript: string;                     // 已拼接的最终结果 + 当前中间结果
  translatePreview: string;               // 翻译模式的译文预览，可为空串
  result: { kind: 'dictation' | 'translation'; text: string } | null;
  paste: { status: PasteStatus; code: string } | null;
  feedback: { code: string; level: 'info' | 'warning' | 'error' | 'actionRequired'; autoHideMs: number } | null;
  hints: DictationHints;
}
```

`feedback.code` 取值：`noSpeech`、`asrFailed`、`networkFailed`、`llmNotConfigured`、`llmFailed`、`audioEmpty`、`micUnavailable`、`cancelled`、`muteRestoreFailed`、`internal`。
`paste.code` 取值：对应需求 R19 的 6 条回退文案，外加 `ok`。

## 4. 命令清单

| 分组 | 命令 | 参数 | 返回 | 说明 |
| --- | --- | --- | --- | --- |
| 应用 | `get_app_info` | — | `AppInfo` | |
| 应用 | `show_main_window` | `{ page: MainPage }` | — | 同时切换页面，发 `app:navigate` |
| 应用 | `hide_main_window` | — | — | 隐藏主窗口到托盘，应用继续运行（v1.2 新增） |
| 应用 | `set_onboarding_active` | `{ active: boolean }` | — | 新手引导期间置为 `true`：此后由快捷键触发的听写一律按 `source: 'onboarding'` 处理（不显示录音条窗口、不粘贴），仍照常发 `dictation:state`；引导结束或跳过时置为 `false`（v1.3 新增）。v1.7 补充：标志为 `true` 并且主窗口可见时才这样处理；主窗口被隐藏后（关闭按钮只是隐藏）按普通快捷键处理。接口形状不变 |
| 应用 | `open_settings` | `{ tab: SettingsTab }` | — | 发 `settings:select-tab` |
| 应用 | `hide_settings` | — | — | |
| 应用 | `open_external_url` | `{ url }` | — | 只允许 http / https |
| 应用 | `open_path` | `{ path }` | — | 资源管理器打开目录或文件 |
| 应用 | `open_windows_microphone_settings` | — | — | |
| 应用 | `restart_app`、`quit_app` | — | — | |
| 录音条 | `get_dictation_state` | — | `DictationState` | |
| 录音条 | `start_dictation` | `{ mode, context?: string, source: 'hotkey' \| 'card' \| 'onboarding' }` | — | 发 `dictation:state` |
| 录音条 | `stop_dictation`、`cancel_dictation` | — | — | |
| 录音条 | `retry_dictation` | `{ historyId }` | — | 重试失败记录 |
| 录音条 | `dismiss_dictation_feedback` | — | — | 关闭结果卡或提示 |
| 录音条 | `set_recorder_passthrough` | `{ passthrough: boolean }` | — | 鼠标穿透开关 |
| 录音条 | `resize_recorder` | `{ width, height }` | — | 按内容调整窗口高度，锚点保持底部居中 |
| 语种 | `open_language_picker` | `{ anchor: { x, y } \| null }` | — | 发 `language-picker:open`；无锚点时屏幕居中 |
| 语种 | `close_language_picker`、`select_target_language` | `{ code }` | — | 选择后写入设置并关闭 |
| 通知 | `dismiss_toast_notice` | `{ kind }` | — | `typingHint` 或 `hotWord` |
| 通知 | `undo_hot_word` | `{ id }` | — | 撤销自动加入的词条 |
| 设置 | `get_settings` | — | `Settings` | |
| 设置 | `update_settings` | `{ patch: Partial<Settings> }` | `Settings` | 不允许改 `hotkeys`，其余字段逐项校验；成功后发 `settings:changed` |
| 设置 | `update_hotkeys` | `{ hotkeys: HotkeyConfig }` | `Settings` | 校验失败返回 `invalidHotkey`、`reservedHotkey`、`duplicateHotkey`、`tooManyKeys`、`duplicateBinding` |
| 设置 | `begin_hotkey_capture`、`end_hotkey_capture` | — | — | 录入期间不触发录音；录入到的按键发 `hotkey:captured` `{ keys: HotkeyKey[] }` |
| 设置 | `set_history_retention` | `{ value }` | — | 缩短期限时先删除超期记录 |
| 设备 | `list_input_devices` | — | `InputDevice[]` | |
| 设备 | `start_mic_test` | `{ deviceId: string \| null }` | — | 最长 10 秒；进度发 `mic-test:update` |
| 设备 | `stop_mic_test` | — | — | |
| 设备 | `read_mic_test_audio` | `{ path: string }` | `MicTestAudio { bytes: number[] }` | 返回试音 WAV 文件的全部字节，供前端回放；只允许读取应用数据目录下的试音文件，路径不在该目录或文件不存在时返回错误码 `fileNotFound`（v1.3 新增） |
| 设备 | `check_microphone` | — | `TestResult` | `code`：`ok`、`noSignal`、`notFound`、`unavailable` |
| 历史 | `list_history` | `{ mode: 'all' \| Mode, query: string, cursor: string \| null, limit: number }` | `Page<HistoryItem>` | 按 `createdAt` 倒序；`query` 匹配原文与结果 |
| 历史 | `get_history` | `{ id }` | `HistoryDetail` | |
| 历史 | `delete_history` | `{ ids: string[] }` | — | 同时删除录音文件 |
| 历史 | `clear_history` | `{ mode: 'all' \| Mode }` | — | |
| 历史 | `export_history_docx` | `{ ids: string[] }` | `{ path: string \| null }` | 用户取消保存时 `path` 为 null |
| 历史 | `save_history_audio` | `{ id }` | `{ path: string \| null }` | |
| 词典 | `list_hot_words` | `{ source: 'all' \| 'manual' \| 'auto', query: string, cursor: string \| null, limit: number }` | `Page<HotWord>` | `import` 来源并入 `manual` |
| 词典 | `add_hot_words` | `{ words: string[] }` | `HotWordImportResult` | |
| 词典 | `update_hot_word` | `{ id, word }` | `HotWord` | |
| 词典 | `delete_hot_words` | `{ ids: string[] }` | — | |
| 词典 | `import_hot_words_file` | `{ path }` | `HotWordImportResult` | |
| 用量 | `get_usage_overview` | `{ mode: 'all' \| Mode }` | `UsageOverview` | |
| 用量 | `get_usage_heatmap` | `{ month: 'YYYY-MM' }` | `HeatmapDay[]` | |
| 诊断 | `list_logs` | `{ limit: number }` | `LogEntry[]` | 已脱敏 |
| 诊断 | `clear_log_view`、`open_log_dir`、`export_logs` | — | `{ path: string \| null }` | 前两个返回空 |
| 诊断 | `get_connection_diagnostics` | — | `ConnectionDiagnostics` | |
| 诊断 | `test_asr_connection`、`test_llm_connection` | — | `TestResult` | |
| 诊断 | `preview_microphone_switch_notification` | — | — | 发送一条“系统默认麦克风已切换”测试通知（需求 R44；v1.5 新增，v1.6 确认签名：无参数，返回 `Promise<void>`；按钮点击只在通知横幅还在屏幕上时有效，见 `docs/work-log.md` 的 R2b 批次） |

## 5. 事件清单（Rust → 前端）

| 事件 | 载荷 | 发给 |
| --- | --- | --- |
| `settings:changed` | `Settings` | 所有窗口 |
| `dictation:state` | `DictationState` | `recorder`、`main`（首页卡片与引导需要同步）、`tray` 由 Rust 内部处理 |
| `hotkey:captured` | `{ keys: HotkeyKey[] }` | `settings` |
| `mic-test:update` | `{ state: 'recording' \| 'done' \| 'noSignal' \| 'error', level: number, elapsedMs: number, hasVoice: boolean, audioPath: string \| null }` | 发起窗口 |
| `toast-notice:show` | `{ kind: 'typingHint', hotkey: string, dismissible: true }` 或 `{ kind: 'hotWord', words: { id: string; word: string }[], durationMs: 3000 }` | `toast-notice` |
| `language-picker:open` | `{ anchor: { x, y } \| null }` | `language-picker` |
| `app:navigate` | `{ page: MainPage }` | `main` |
| `settings:select-tab` | `{ tab: SettingsTab }` | `settings` |

通知条只有 `typingHint`（需求 R42）和 `hotWord`（需求 R43）两种。需求 R44（系统默认麦克风切换通知）走 Windows 系统通知，由 Rust 直接发出，不经过通知条窗口：通知文字「系统默认麦克风已切换」/ “Default microphone changed”，按钮「打开设置」/ “Open settings” 点击后打开设置窗口并切到 `general` 标签。前端只通过诊断页的 `preview_microphone_switch_notification` 命令发测试通知。

## 6. 窗口与入口

| 窗口标签 | 地址 | 说明 |
| --- | --- | --- |
| `main` | `index.html` | 无参数 |
| `settings` | `index.html?window=settings` | |
| `recorder` | `index.html?window=recorder` | |
| `language-picker` | `index.html?window=language-picker` | |
| `toast-notice` | `index.html?window=toast-notice` | |

浏览器预览：没有 Tauri 运行时（`window.__TAURI_INTERNALS__` 不存在）时，`src/bridge/index.ts` 自动改用 `src/bridge/mock/`。模拟层用 `localStorage` 保存设置与历史，并内置一段脚本化的听写流程（开始后音量起伏、中间结果逐步出现、结束后给出结果）。Playwright 验收通过查询参数控制场景，例如 `?window=recorder&scenario=long`。

## 7. 模拟层与真实实现的切换规则

- 生产构建里模拟层只在上述条件成立时启用；Tauri 运行时存在而命令调用失败时，界面显示错误，不回退到模拟数据。
- 模拟层不得被 Rust 侧或任何构建脚本引用。

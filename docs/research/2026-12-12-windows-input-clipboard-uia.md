# Windows 全局按键、剪贴板、文字输入与 UI Automation 调研

| 项目 | 内容 |
| --- | --- |
| 文档版本 | v1.0 |
| 日期 | 2026-12-12 |
| 方法 | 只读调研 Microsoft Learn、docs.rs 与各库源码；`windows` crate 版本 0.101.0 |

## 1. 全局检测按键的按下与松开

| 方式 | 能否收到松开 | 说明 |
| --- | --- | --- |
| `tauri-plugin-global-shortcut` 2.4.1（依赖 `global-hotkey` ^0.8，最新 0.11.0） | 可以，但是轮询合成的 | 底层 `RegisterHotKey`（`WM_HOTKEY` 只有按下）；0.8.0 每 50 ms、0.11.0 每 10 ms 轮询 `GetAsyncKeyState`。支持 `CapsLock`、`Ctrl+Alt+D`，**不支持单独的修饰键** |
| Win32 `RegisterHotKey` | 不可以 | `MOD_ALT` 等不区分左右，不能单独绑定修饰键 |
| `SetWindowsHookExW(WH_KEYBOARD_LL, ...)` | 可以，真实事件 | `LowLevelKeyboardProc` 收到 `WM_KEYDOWN`、`WM_KEYUP`、`WM_SYSKEYDOWN`、`WM_SYSKEYUP` 和 `KBDLLHOOKSTRUCT`（如 `VK_RMENU`、`VK_CAPITAL`）；要调用 `CallNextHookEx`，结束时 `UnhookWindowsHookEx`。需要一个带消息循环（`GetMessageW`）的专用线程；不注入其他进程，不需要单独的 DLL。回调处理超过 `LowLevelHooksTimeout` 会被系统静默摘除 |
| 封装库 | 见右 | `rdev` 0.5.3（2023-06 停更，有松开）、`mki` 0.2.3（2022-10 停更）、`inputbot` 0.6.0（2023-08 停更，`bind_release`）、`windows-hotkeys` 0.2.1（`RegisterHotKey`，无松开）、`livesplit-hotkey` 0.8.1（2026-06 活跃，只有按下回调） |

`windows` 0.101.0 需要的 features：`Win32_UI_WindowsAndMessaging`、`Win32_UI_Input_KeyboardAndMouse`、`Win32_Foundation`。

对本项目的含义：原版默认快捷键是单独的右 Alt，并且要区分按下与松开，所以采用 `WH_KEYBOARD_LL` 钩子，自己写在专用线程里，不依赖停更的封装库。

## 2. 向焦点窗口输入文字

| 方式 | 优点 | 缺点 |
| --- | --- | --- |
| `SendInput` + `KEYEVENTF_UNICODE` | 不碰剪贴板 | 逐字符发送，长文本慢（Espanso 超过 100 个字符就改用剪贴板） |
| 剪贴板 + `Ctrl+V` | 长文本和中文快（Handy 采用，带恢复延迟） | 要先备份、事后恢复剪贴板 |

- `KEYEVENTF_UNICODE` 的写法：`INPUT_KEYBOARD`，`KEYBDINPUT { wVk: 0, wScan: utf16, dwFlags: KEYEVENTF_UNICODE [| KEYEVENTF_KEYUP] }`，产生 `VK_PACKET`（0xE7）。
- 终端：`WindowsTerminal.exe` 默认 `ctrl+shift+v` 或 `shift+insert`；`alacritty.exe` 相同。
- 权限隔离（UIPI）：普通权限进程发出的 `SendInput` 对管理员权限窗口静默失败，返回值和 `GetLastError` 都不提示。检测方法：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `OpenProcessToken(.., TOKEN_QUERY)` + `GetTokenInformation`（`TokenElevation` / `TokenIntegrityLevel`）。可行的处理：程序清单写 `uiAccess="true"`（要求签名并安装到受 UAC 保护的目录）、以管理员身份运行本程序、或提示用户手动粘贴。

## 3. 剪贴板备份与恢复

- `windows` 0.101.0：`Win32_System_DataExchange`（`OpenClipboard`、`CloseClipboard`、`EmptyClipboard`、`EnumClipboardFormats`、`GetClipboardData`、`SetClipboardData`、`RegisterClipboardFormatW`）、`Win32_System_Memory`（`GlobalAlloc`、`GMEM_MOVEABLE`、`GlobalLock`、`GlobalUnlock`、`GlobalSize`）、`Win32_System_Ole`（`CF_UNICODETEXT`、`CF_HDROP`、`CF_DIB`、`CF_DIBV5`、`CF_BITMAP`）。跳过不是 HGLOBAL 的 GDI 或所有者格式（`CF_BITMAP`、`CF_ENHMETAFILE`、`CF_OWNERDISPLAY`）。
- `clipboard-win` 5.5.0：`raw::EnumFormats`、`raw::get_vec`、`formats::RawData`、`raw::set_without_clear`、`raw::set_file_list`、`formats::FileList`。
- `arboard` 3.7.0：支持文本、图片、HTML、文件列表，不能枚举或恢复任意多格式内容。
- 延迟渲染：剪贴板所有者用 `NULL` 调 `SetClipboardData`，等别人来取时才生成数据。`GetClipboardData` 会同步触发 `WM_RENDERFORMAT`；`EmptyClipboard` 触发 `WM_DESTROYCLIPBOARD` 并丢弃尚未渲染的数据。**所以备份前必须先把每种格式取一遍强制渲染**；响应慢的所有者会卡住，取不到的格式直接跳过。

## 4. 用 UI Automation 校验粘贴是否成功

- `windows` 0.101.0（features `Win32_UI_Accessibility`、`Win32_System_Com`）：`CoInitializeEx` 后 `CoCreateInstance(&CUIAutomation, CLSCTX_INPROC_SERVER)`，`IUIAutomation::GetFocusedElement`，`UIA_ValuePatternId`（`IUIAutomationValuePattern::CurrentValue`，只有单行编辑框支持），`UIA_TextPatternId` / `UIA_TextPattern2Id`（`DocumentRange`、`GetSelection`、`GetCaretRange`，`IUIAutomationTextRange::GetText`、`GetBoundingRectables`——折叠的选区或屏幕外返回空数组）。
- `uiautomation` 0.26.0（2026-12 仍在维护）：`get_focused_element`、`UIValuePattern::get_value`、`UITextPattern::get_selection` / `get_caret_range` / `get_document_range`、`UITextRange::get_text`；没有封装 `GetBoundingRectangles`，可以写 `range.as_ref().GetBoundingRectangles()`。
- 限制：Chrome 和 Electron 程序在有辅助功能客户端连接之前不开启无障碍树（或加启动参数 `--force-renderer-accessibility`）；Chromium 的原生 UIA 提供方由 `--enable-features=UiaProvider` 控制。

## 5. 取当前选中的文字

先试 `IUIAutomationTextPattern::GetSelection` + `GetText(-1)`（不动剪贴板）；不支持时退回 `Ctrl+C` 加剪贴板备份恢复，用 `GetClipboardSequenceNumber` 前后对比确认复制确实发生。

## 6. 前台窗口信息

`GetForegroundWindow`、`GetWindowThreadProcessId`、`GetWindowTextW`（`Win32_UI_WindowsAndMessaging`）；`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, ...)` + `QueryFullProcessImageNameW`（`Win32_System_Threading`，Vista 起，对管理员权限的进程同样有效）。按进程文件名不分大小写匹配（`WeChat.exe`、`chrome.exe`、`WINWORD.EXE`、`WindowsTerminal.exe`）。

## 7. 悬浮窗定位（多显示器、不同缩放比例）

- Win32：`GetCursorPos`、`GetGUIThreadInfo`（`GUITHREADINFO.rcCaret`）、`ClientToScreen`、`EnumDisplayMonitors`、`MonitorFromPoint`、`GetMonitorInfoW`、`GetDpiForMonitor`（`Win32_UI_HiDpi`，受进程 DPI 感知设置影响）。
- Tauri 2.13.0：`available_monitors()`、`monitor_from_point()`、`Monitor::position()`（`PhysicalPosition<i32>`）、`size()`、`work_area()`（`PhysicalRect<i32, u32>`）、`scale_factor()`，`set_position(Position::Physical(PhysicalPosition::new(x, y)))`。
- 定位规则：UI Automation 的光标或选区矩形 → `GetGUIThreadInfo.rcCaret` 加 `ClientToScreen` → `GetCursorPos`，最后限制在 `Monitor::work_area()` 之内。

## 8. 保存密钥

- `keyring` 4.2.0：`Entry::new(service, username)`，`set_password`、`get_password`、`set_secret`、`get_secret`、`delete_credential`。Windows 凭据管理器单个凭据上限 `CRED_MAX_CREDENTIAL_BLOB_SIZE` = 2560 字节。
- DPAPI 备选：`windows` 0.101.0 的 `CryptProtectData` / `CryptUnprotectData`（`Win32_Security_Cryptography`），或 `windows-dpapi` 0.2.0（`encrypt_data(..., Scope::User, None)` / `decrypt_data`）。

## 9. 检测粘贴后的手动修改

- UI Automation 事件：`AddAutomationEventHandler`（`UIA_Text_TextChangedEventId`）、`AddPropertyChangedEventHandler`（`UIA_ValueValuePropertyId`）；这些事件在文字没变时也可能触发，所以事件之后还要做文本对比。
- 实用做法：`WH_KEYBOARD_LL` 监听打字、Backspace、Delete、Ctrl+Z，并且焦点仍在同一个 `HWND` 时，防抖后读取 UI Automation 文本并与粘贴内容对比。会漏掉纯鼠标操作，以及不暴露 UI Automation 文本的控件。

## 10. 风险

- `WH_KEYBOARD_LL` 回调超时会被静默摘除，没有任何通知。
- 对管理员权限窗口的输入被静默丢弃，粘贴前要先判断权限级别。
- 备份剪贴板时遇到响应慢的所有者会卡住；GDI 句柄类格式不能直接 `GlobalLock` 复制。
- UI Automation 的空缺：Chromium/Electron 第一次查询时无障碍树还没建好；多行编辑框没有 `ValuePattern`；很多提供方对折叠的光标范围返回空矩形。
- Windows 凭据管理器单个凭据上限 2560 字节，更长的内容要用 DPAPI 加密文件。

## 11. 未验证

- 未签名的 Rust 程序使用 `WH_KEYBOARD_LL` 被杀毒软件或 Windows Defender 误报的概率。
- 各常用软件（微信、Word、VS Code、浏览器、UWP、Electron、终端）的逐项兼容情况：中文输入法下的 `KEYEVENTF_UNICODE`、UI Automation 的 `TextPattern` / `ValuePattern` 支持情况、`GetSelection` 的可靠性。
- `WindowsTerminal.exe` 和 `alacritty.exe` 以外终端的默认粘贴快捷键（`mintty.exe`、`wezterm-gui.exe`、`kitty.exe`、`Hyper.exe`、`Tabby.exe`、`conhost.exe`）。
- Excel、Word 的私有剪贴板格式在备份恢复时是否会损坏或取消复制模式。
- 微信 4.0 的进程名是 `WeChat.exe` 还是 `Weixin.exe`；UWP 程序 `ApplicationFrameHost.exe` 的子窗口 `CoreWindow` 进程如何解析。

## 12. 主要来源

- 低级键盘钩子：https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc ；https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowshookexw
- `RegisterHotKey`：https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey
- global-hotkey Windows 实现：https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/windows/mod.rs
- `KEYBDINPUT`：https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput ；`SendInput`：https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput
- UI Automation 安全概述：https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-securityoverview
- 剪贴板格式：https://learn.microsoft.com/en-us/windows/win32/dataxchg/standard-clipboard-formats ；剪贴板操作：https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-operations
- clipboard-win：https://github.com/DoumanAsh/clipboard-win/blob/master/src/raw.rs ；arboard：https://github.com/1Password/arboard/blob/master/src/lib.rs
- UI Automation：https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomation-getfocusedelement ；文本模式 https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern2-getcaretrange
- uiautomation-rs：https://github.com/leexgone/uiautomation-rs/blob/main/crates/uiautomation/src/patterns.rs
- Chromium 无障碍：https://chromium.googlesource.com/chromium/src/+/main/docs/accessibility/browser/uiautomation.md
- keyring-rs：https://github.com/open-source-cooperative/keyring-rs/blob/main/src/v1.rs ；凭据结构：https://learn.microsoft.com/en-us/windows/win32/api/wincred/ns-wincred-credentialw
- DPAPI：https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata
- Handy 的剪贴板处理：https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs
